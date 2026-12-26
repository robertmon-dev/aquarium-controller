use anyhow::{Context, Result};
use reqwest::{Client, Url};
use serde::Deserialize;

use crate::domain::{Boot, Fault, Flood, Notice, Reading, Subject, Telemetry, Vitals};
use crate::ports::{DeviceFeed, Snapshot};

mod transport;

use transport::Transport;

pub struct Device {
    transport: Transport,
}

impl Device {
    pub fn new(client: Client, endpoint: Url, token: String) -> Self {
        Self {
            transport: Transport::new(client, endpoint, token),
        }
    }
}

#[derive(Deserialize)]
struct TelemetryDto {
    system_health: HealthDto,
    temperature: TemperatureDto,
    co2: Co2Dto,
    flood: Option<FloodDto>,
    leak_detected: bool,
    #[serde(default)]
    heaters: Option<HeatersDto>,
    #[serde(default)]
    pumps: Option<PumpsDto>,
    #[serde(default)]
    water_level: Option<WaterLevelDto>,
    #[serde(default)]
    reservoir: Option<ReservoirDto>,
    #[serde(default)]
    floats: Option<FloatsDto>,
    #[serde(default)]
    run_mode: Option<String>,
}

#[derive(Deserialize)]
struct HeatersDto {
    tank: HeaterDto,
    sump: HeaterDto,
}

#[derive(Deserialize)]
struct HeaterDto {
    fault: Option<String>,
}

#[derive(Deserialize)]
struct PumpsDto {
    #[serde(default)]
    circulation_starved: bool,
    #[serde(default)]
    return_held_after_drain: bool,
    #[serde(default)]
    level_sensors_suspect: bool,
}

#[derive(Deserialize)]
struct WaterLevelDto {
    expander: Option<ExpanderDto>,
}

#[derive(Deserialize)]
struct ExpanderDto {
    state: String,
}

#[derive(Deserialize)]
struct ReservoirDto {
    fault: Option<String>,
}

#[derive(Deserialize)]
struct FloatsDto {
    available: bool,
    sump_min: Option<String>,
    sump_max: Option<String>,
    reservoir_min: Option<String>,
    reservoir_max: Option<String>,
    #[serde(default)]
    power_suspect: bool,
    #[serde(default)]
    suspect_sensors: Vec<String>,
}

#[derive(Deserialize)]
struct RecordDto {
    record: String,
}

#[derive(Deserialize)]
struct HealthDto {
    uptime_seconds: u64,
    #[serde(default)]
    storage_records: Vec<RecordDto>,
    #[serde(default)]
    last_reset: Option<LastResetDto>,
}

#[derive(Deserialize)]
struct LastResetDto {
    reason: String,
    unexpected: bool,
    #[serde(default)]
    stalled_loop: Option<String>,
    boot_id: u32,
}

#[derive(Deserialize)]
struct TemperatureDto {
    tank_celsius: Option<f32>,
    sump_celsius: Option<f32>,
    #[serde(default = "assumed_available")]
    available: bool,
}

const fn assumed_available() -> bool {
    true
}

#[derive(Deserialize)]
struct Co2Dto {
    #[serde(default)]
    ph_latched: bool,
    #[serde(default)]
    fault: Option<String>,
}

#[derive(Deserialize)]
struct FloodDto {
    latched: bool,
    #[serde(default)]
    probes: Option<ProbesDto>,
}

#[derive(Deserialize)]
struct ProbesDto {
    reservoir: bool,
    sump: bool,
}

impl DeviceFeed for Device {
    async fn fetch(&self) -> Result<Snapshot> {
        let body = self.transport.get().await?;
        parse_snapshot(String::from_utf8(body).context("controller telemetry is not UTF-8")?)
    }
}

fn parse_snapshot(payload: String) -> Result<Snapshot> {
    let dto: TelemetryDto =
        serde_json::from_str(&payload).context("unreadable controller telemetry")?;
    let faults = faults(&dto);
    let debug = dto.run_mode.as_deref() == Some("debug");
    let reading = Reading {
        telemetry: Telemetry::Fresh {
            uptime_s: dto.system_health.uptime_seconds,
        },
        vitals: (dto.system_health.uptime_seconds > 0).then(|| Vitals {
            flood: flood(&dto),
            tank_c: dto.temperature.tank_celsius,
            sump_c: dto.temperature.sump_celsius,
            ph_latched: dto.co2.ph_latched,
            faults,
            debug,
        }),
        boot: dto.system_health.last_reset.as_ref().map(|reset| Boot {
            id: reset.boot_id,
            unexpected: reset.unexpected,
            cause: Subject::new(&match &reset.stalled_loop {
                Some(stalled) => format!("{}:{stalled}", reset.reason),
                None => reset.reason.clone(),
            }),
            debug,
        }),
    };
    Ok(Snapshot { reading, payload })
}

fn flood(dto: &TelemetryDto) -> Flood {
    let probes = dto.flood.as_ref().and_then(|flood| flood.probes.as_ref());
    Flood {
        under_reservoir: probes.is_some_and(|probes| probes.reservoir),
        under_sump: probes.is_some_and(|probes| probes.sump),
        unlocated: dto.leak_detected && probes.is_none(),
        latched: dto.flood.as_ref().is_some_and(|flood| flood.latched),
    }
}

fn faults(dto: &TelemetryDto) -> Vec<Fault> {
    let mut found = Vec::new();
    let mut report = |notice, subject: &str| {
        let fault = Fault {
            notice,
            subject: Subject::new(subject),
        };
        if !found.contains(&fault) {
            found.push(fault);
        }
    };
    let probes = &dto.temperature;
    let tank_lost = probes.available && probes.tank_celsius.is_none();
    let sump_lost = probes.available && probes.sump_celsius.is_none();
    match (tank_lost, sump_lost) {
        (true, true) => report(Notice::TemperatureProbeLost, ""),
        (true, false) => report(Notice::TemperatureProbeLost, "tank"),
        (false, true) => report(Notice::TemperatureProbeLost, "sump"),
        (false, false) => {}
    }
    if let Some(heaters) = &dto.heaters {
        for (part, heater, probe_lost) in [
            ("tank", &heaters.tank, tank_lost),
            ("sump", &heaters.sump, sump_lost),
        ] {
            match heater.fault.as_deref() {
                Some("probe_divergence") => report(Notice::HeaterProbeDivergence, ""),
                Some("sensor_fault") if !probe_lost => {
                    report(Notice::HeaterSensorFault, part);
                }
                Some("over_temperature") => report(Notice::HeaterOverTemperature, part),
                Some("output_error") => report(Notice::HeaterOutputFault, part),
                _ => {}
            }
        }
    }
    if let Some(pumps) = &dto.pumps {
        for (active, notice) in [
            (pumps.circulation_starved, Notice::CirculationStarved),
            (pumps.return_held_after_drain, Notice::ReturnHeld),
            (pumps.level_sensors_suspect, Notice::LevelSensorsSuspect),
        ] {
            if active {
                report(notice, "");
            }
        }
    }
    let expander = dto
        .water_level
        .as_ref()
        .and_then(|water| water.expander.as_ref());
    if expander.is_some_and(|expander| expander.state != "ready") {
        report(Notice::ExpanderUnavailable, "");
    }
    if let Some(floats) = &dto.floats {
        if !floats.available {
            report(Notice::FloatsUnavailable, "");
        } else if floats.power_suspect {
            report(Notice::FloatsPowerSuspect, "");
        } else {
            for (role, state) in [
                ("sump_min", &floats.sump_min),
                ("sump_max", &floats.sump_max),
                ("reservoir_min", &floats.reservoir_min),
                ("reservoir_max", &floats.reservoir_max),
            ] {
                if state.as_deref() == Some("tripped") {
                    report(Notice::FloatTripped, role);
                }
            }
            for sensor in &floats.suspect_sensors {
                report(Notice::FloatSensorMismatch, sensor);
            }
        }
    }
    if let Some(fault) = dto
        .reservoir
        .as_ref()
        .and_then(|barrel| barrel.fault.as_deref())
    {
        report(Notice::BarrelFault, fault);
    }
    if dto.co2.fault.is_some() {
        report(Notice::Co2ValveFault, "");
    }
    for record in &dto.system_health.storage_records {
        report(Notice::StorageFault, &record.record);
    }
    found
}

#[cfg(test)]
mod signed_fetch;
#[cfg(test)]
mod tests;
