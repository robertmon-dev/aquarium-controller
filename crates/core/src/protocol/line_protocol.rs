use std::fmt::{self, Write};

use crate::domain::floats::{FloatState, FloatsMetricsDto};
use crate::domain::metrics::{LightingProfile, SystemMode, TankTelemetryDto, WaterLevelEntryDto};
use crate::domain::pump::{
    OperationEvent, OperationKind, OperationResult, OperationState, PumpsTelemetry, Supervision,
};
use crate::domain::reservoir::{FillEvent, FillTrigger};
use crate::domain::water::ExpanderState;

struct Fields(String);

impl Fields {
    fn new() -> Self {
        Self(String::new())
    }

    fn separate(&mut self) {
        if !self.0.is_empty() {
            self.0.push(',');
        }
    }

    fn float(&mut self, key: &str, value: f32) {
        if !value.is_finite() {
            return;
        }

        self.separate();
        let _ = write!(self.0, "{key}={value}");
    }

    fn optional_float(&mut self, key: &str, value: Option<f32>) {
        if let Some(value) = value {
            self.float(key, value);
        }
    }

    fn integer<T: fmt::Display>(&mut self, key: &str, value: T) {
        self.separate();
        let _ = write!(self.0, "{key}={value}i");
    }

    fn optional_integer<T: fmt::Display>(&mut self, key: &str, value: Option<T>) {
        if let Some(value) = value {
            self.integer(key, value);
        }
    }

    fn boolean(&mut self, key: &str, value: bool) {
        self.separate();
        let _ = write!(self.0, "{key}={value}");
    }

    fn string(&mut self, key: &str, value: &str) {
        self.separate();
        let _ = write!(self.0, "{key}=\"{value}\"");
    }

    fn finish(self) -> Option<String> {
        (!self.0.is_empty()).then_some(self.0)
    }
}

fn line(measurement: &str, fields: Fields, timestamp_s: u64) -> Option<String> {
    Some(format!("{measurement} {} {timestamp_s}", fields.finish()?))
}

fn profile_name(profile: LightingProfile) -> &'static str {
    match profile {
        LightingProfile::Off => "off",
        LightingProfile::Sunrise => "sunrise",
        LightingProfile::Daylight => "daylight",
        LightingProfile::Sunset => "sunset",
        LightingProfile::Moonlight => "moonlight",
    }
}

fn mode_name(mode: &SystemMode) -> &'static str {
    match mode {
        SystemMode::Normal => "normal",
        SystemMode::Maintenance => "maintenance",
        SystemMode::EmergencyLockout => "emergency_lockout",
    }
}

fn temperature(snapshot: &TankTelemetryDto) -> Fields {
    let heaters = &snapshot.heaters;
    let faults = [heaters.tank, heaters.sump]
        .iter()
        .filter(|heater| heater.fault.is_some())
        .count();

    let mut fields = Fields::new();
    fields.optional_float("tank_c", snapshot.temperature.tank_celsius);
    fields.optional_float("sump_c", snapshot.temperature.sump_celsius);
    fields.boolean("healthy", snapshot.temperature.sensors_healthy);
    fields.float("target_tank_c", heaters.tank.target_celsius);
    fields.float("target_sump_c", heaters.sump.target_celsius);
    fields.boolean("heater_tank", heaters.tank.active);
    fields.boolean("heater_sump", heaters.sump.active);
    fields.integer("heater_fault", faults);
    fields
}

fn filtration(snapshot: &TankTelemetryDto) -> Fields {
    let mut fields = Fields::new();
    fields.optional_float("flow_lph", snapshot.filtration.flow_rate_lph);
    fields.boolean("flow_ok", snapshot.filtration.flow_ok);
    fields.boolean("relay", snapshot.filtration.filter_relay_active);
    fields
}

fn tds(snapshot: &TankTelemetryDto) -> Fields {
    let mut fields = Fields::new();
    fields.optional_float("ppm", snapshot.tds.ppm);
    fields.optional_float("ec", snapshot.tds.ec_us_cm);
    fields
}

fn ato(snapshot: &TankTelemetryDto) -> Fields {
    let mut fields = Fields::new();
    if snapshot.water_level.available {
        fields.boolean("sump_low", snapshot.ato.sump_water_low);
        fields.boolean("reservoir_empty", snapshot.ato.reservoir_empty);
    }
    fields.boolean("pump_active", snapshot.ato.pump_active);
    fields.integer("last_fill_ms", snapshot.ato.last_fill_duration_ms);
    fields
}

fn health(snapshot: &TankTelemetryDto) -> Fields {
    let mut fields = Fields::new();
    fields.integer("uptime_s", snapshot.system_health.uptime_seconds);
    fields.optional_integer("rssi_dbm", snapshot.system_health.wifi_rssi_dbm);
    fields.integer("free_heap_kb", snapshot.system_health.free_heap_kb);
    fields.optional_integer(
        "min_free_stack_kb",
        snapshot.system_health.min_free_stack_kb,
    );
    fields.integer(
        "storage_faults",
        snapshot.system_health.storage_records.len(),
    );
    fields.string("mode", mode_name(&snapshot.system_mode));
    fields.boolean("leak", snapshot.leak_detected);
    fields.boolean("flood_latched", snapshot.flood.latched);
    if let Some(probes) = snapshot.flood.probes {
        fields.boolean("flood_reservoir", probes.reservoir);
        fields.boolean("flood_sump", probes.sump);
    }
    fields.boolean("water_healthy", snapshot.water_level.sensors_healthy);
    if let Some(expander) = snapshot.water_level.expander {
        fields.boolean("expander_ready", expander.state == ExpanderState::Ready);
        fields.integer("expander_restores", expander.restores);
    }
    fields
}

fn floats(floats: &FloatsMetricsDto) -> Fields {
    let mut fields = Fields::new();
    fields.boolean("available", floats.available);
    fields.boolean("power_suspect", floats.power_suspect);
    fields.integer("suspect_sensors", floats.suspect_sensors.len());
    for (name, state) in [
        ("sump_min_tripped", floats.sump_min),
        ("sump_max_tripped", floats.sump_max),
        ("reservoir_min_tripped", floats.reservoir_min),
        ("reservoir_max_tripped", floats.reservoir_max),
    ] {
        if let Some(state) = state {
            fields.boolean(name, state == FloatState::Tripped);
        }
    }
    if let Some(expander) = floats.expander {
        fields.boolean("expander_ready", expander.state == ExpanderState::Ready);
        fields.integer("expander_restores", expander.restores);
    }
    fields
}

fn lighting(snapshot: &TankTelemetryDto) -> Fields {
    let lighting = &snapshot.lighting;
    let mut fields = Fields::new();
    if lighting.available {
        fields.string("profile", profile_name(lighting.profile));
        fields.integer("red_pct", lighting.channels.red_pct);
        fields.integer("green_pct", lighting.channels.green_pct);
        fields.integer("blue_pct", lighting.channels.blue_pct);
        fields.integer("white_pct", lighting.channels.white_pct);
        fields.boolean("override", lighting.override_active);
    }
    if snapshot.sump_light.available {
        fields.boolean("sump_light", snapshot.sump_light.on);
    }
    fields
}

fn co2(snapshot: &TankTelemetryDto) -> Fields {
    let co2 = &snapshot.co2;
    let mut fields = Fields::new();
    fields.optional_float("ph", co2.current_ph);
    fields.optional_float("electrode_health", co2.ph_electrode_health);
    if co2.available {
        fields.boolean("solenoid_open", co2.solenoid_open);
        fields.boolean("manual_lock", co2.manual_lock);
        fields.boolean("ph_latched", co2.ph_latched);
        fields.boolean("fault", co2.fault.is_some());
    }
    fields
}

fn water_change_phase(pumps: &PumpsTelemetry) -> u8 {
    if pumps.operation_kind != Some(OperationKind::WaterChange) {
        return 0;
    }

    match pumps.operation_state {
        OperationState::Idle => 0,
        OperationState::Draining => 1,
        OperationState::Settling => 2,
        OperationState::Refilling => 3,
        OperationState::Resuming => 4,
        OperationState::Suspended => 5,
    }
}

fn pumps(snapshot: &TankTelemetryDto) -> Fields {
    let pumps = &snapshot.pumps;
    let topping_off = pumps.operation_kind == Some(OperationKind::TopOff)
        && pumps.operation_state != OperationState::Idle;

    let mut fields = Fields::new();
    fields.boolean("pump_return", pumps.return_pump);
    fields.boolean("uv", pumps.uv);
    fields.boolean("pump_makeup", pumps.makeup);
    fields.boolean("pump_drain", pumps.drain);
    fields.integer("water_change_phase", water_change_phase(pumps));
    fields.boolean("top_off", topping_off);
    fields.boolean("circulation_starved", pumps.circulation_starved);
    fields.boolean("level_sensors_suspect", pumps.level_sensors_suspect);
    fields.boolean("return_held_after_drain", pumps.return_held_after_drain);
    fields.boolean("invalidation_pending", pumps.invalidation_pending);
    fields.string("supervision", supervision_name(pumps.supervision));
    fields.boolean("refill_pending", pumps.refill_pending);
    fields
}

fn reservoir(snapshot: &TankTelemetryDto) -> Fields {
    let reservoir = &snapshot.reservoir;
    let mut fields = Fields::new();
    fields.boolean("ro_valve", reservoir.ro_valve);
    fields.boolean("booster", reservoir.booster);
    fields.boolean("tap_valve", reservoir.tap_valve);
    fields.boolean("mixer", reservoir.mixer);
    fields.integer("fill_phase", reservoir.phase.code());
    fields.optional_float("tds_ppm", reservoir.tds_ppm);
    fields.boolean("water_change_active", reservoir.water_change_active);
    fields.boolean("held_after_reboot", reservoir.held_after_reboot);
    fields.boolean("auto_latched", reservoir.auto_latched);
    fields.boolean("fault", reservoir.fault.is_some());
    fields
}

fn trigger_name(trigger: FillTrigger) -> &'static str {
    match trigger {
        FillTrigger::Manual => "manual",
        FillTrigger::Auto => "auto",
    }
}

pub fn encode_fill(event: &FillEvent) -> Option<String> {
    let record = event.record;
    let timestamp_s = record.finished_at?;

    let mut fields = Fields::new();
    fields.optional_float("final_tds_ppm", record.final_tds_ppm);
    fields.integer("ro_s", record.ro_s);
    fields.integer("tap_s", record.tap_s);
    fields.integer("mix_s", record.mix_s);
    fields.integer("ro_pulses", record.ro_pulses);
    fields.integer("tap_pulses", record.tap_pulses);
    fields.integer("duration_s", record.duration_s);
    fields.optional_float("ro_l", event.ro_l);
    fields.optional_float("tap_l", event.tap_l);

    line(
        &format!(
            "aquarium_reservoir_fill,result={},trigger={}",
            record.result.name(),
            trigger_name(record.trigger)
        ),
        fields,
        timestamp_s,
    )
}

fn supervision_name(supervision: Supervision) -> &'static str {
    match supervision {
        Supervision::Active => "active",
        Supervision::Unavailable => "unavailable",
        Supervision::Off => "off",
    }
}

fn kind_name(kind: OperationKind) -> &'static str {
    match kind {
        OperationKind::TopOff => "top_off",
        OperationKind::WaterChange => "water_change",
        OperationKind::FullDrain => "full_drain",
        OperationKind::FullFill => "full_fill",
    }
}

fn result_name(result: OperationResult) -> &'static str {
    match result {
        OperationResult::Completed => "completed",
        OperationResult::Overflow => "overflow",
        OperationResult::SumpFull => "sump_full",
        OperationResult::ReservoirEmpty => "reservoir_empty",
        OperationResult::Aborted => "aborted",
        OperationResult::InterruptedByReboot => "interrupted_by_reboot",
        OperationResult::RefillTimeout => "refill_timeout",
        OperationResult::DrainTimeout => "drain_timeout",
        OperationResult::Incomplete => "incomplete",
        OperationResult::Emptied => "emptied",
    }
}

pub fn encode_operation(event: &OperationEvent) -> Option<String> {
    let timestamp_s = event.finished_at?;
    let record = event.record;

    let mut fields = Fields::new();
    fields.integer("drain_ran_s", record.drain_ran_s);
    fields.integer("settle_ran_s", record.settle_ran_s);
    fields.integer("refill_ran_s", record.refill_ran_s);
    fields.optional_float("drained_l", event.drained_l);
    fields.optional_float("refilled_l", event.refilled_l);
    fields.boolean("resumed", record.resumed);
    fields.boolean("follow_up", record.follow_up);

    line(
        &format!(
            "aquarium_pump_operation,kind={},result={}",
            kind_name(record.kind),
            result_name(record.result)
        ),
        fields,
        timestamp_s,
    )
}

fn water_level(entry: WaterLevelEntryDto) -> Fields {
    let mut fields = Fields::new();
    fields.boolean("wet", entry.wet);
    fields.boolean("faulty", entry.faulty);
    fields
}

pub fn encode(snapshot: &TankTelemetryDto) -> Option<String> {
    let timestamp_s = snapshot.timestamp_epoch_s;
    if timestamp_s == 0 {
        return None;
    }

    let sensors = [
        ("sump_mechanical", snapshot.water_level.sump_mechanical),
        ("sump_biological", snapshot.water_level.sump_biological),
        ("sump_pump", snapshot.water_level.sump_pump),
        ("main_tank", snapshot.water_level.main_tank),
        ("sump_reserve", snapshot.water_level.sump_reserve),
        ("sump_return_level", snapshot.water_level.sump_return_level),
        ("reservoir_ready", snapshot.water_level.reservoir_ready),
        ("reservoir_full", snapshot.water_level.reservoir_full),
    ];

    let mut lines = Vec::new();
    lines.extend(line(
        "aquarium_temperature",
        temperature(snapshot),
        timestamp_s,
    ));
    lines.extend(line("aquarium_health", health(snapshot), timestamp_s));
    lines.extend(line("aquarium_lighting", lighting(snapshot), timestamp_s));
    lines.extend(line("aquarium_co2", co2(snapshot), timestamp_s));
    lines.extend(line("aquarium_tds", tds(snapshot), timestamp_s));
    lines.extend(line(
        "aquarium_filtration",
        filtration(snapshot),
        timestamp_s,
    ));
    lines.extend(line("aquarium_ato", ato(snapshot), timestamp_s));
    lines.extend(line("aquarium_pumps", pumps(snapshot), timestamp_s));
    lines.extend(line("aquarium_reservoir", reservoir(snapshot), timestamp_s));

    if let Some(state) = &snapshot.floats {
        lines.extend(line("aquarium_floats", floats(state), timestamp_s));
    }

    for (tag, entry) in sensors
        .into_iter()
        .filter(|_| snapshot.water_level.available)
    {
        lines.extend(line(
            &format!("aquarium_water_level,sensor={tag}"),
            water_level(entry),
            timestamp_s,
        ));
    }

    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests;
