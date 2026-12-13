use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::application::drained::DrainedFeed;
use crate::domain::calibration::{ActiveCalibration, PhCalibration};
use crate::domain::floats::FloatsMetricsDto;
use crate::domain::metrics::{ProbeVoltagesDto, RunMode, TankTelemetryDto, WaterLevelMetricsDto};
use crate::domain::pump::{LevelConditions, OperationKind};
use crate::domain::storage::StorageRecordDto;
use crate::domain::supervision::LastResetDto;
use crate::ports::outbound::{
    CalibrationSource, Clock, Co2StatusSource, FloatSource, HeaterStatusSource,
    LightingStatusSource, PhReader, PhSample, PhSampleSink, ProbeVoltageSink, PumpStatusSource,
    ReservoirStatusSource, StorageFaultSource, SumpLightStatusSource, SystemHealthProvider,
    TdsReader, TdsSample, TdsSampleSink, TelemetrySink, TemperatureReader, TemperatureSample,
    TemperatureSampleSink, TemperatureSensorRole, WaterLevelSource,
};
use crate::protocol::{ph, tds};

pub struct TelemetrySources<R, C, H, O, W, A, K, T, P, V, U, G> {
    pub temperature: R,
    pub clock: C,
    pub health: H,
    pub lighting: O,
    pub levels: W,
    pub analog: A,
    pub calibration: K,
    pub heaters: T,
    pub pumps: P,
    pub reservoir: V,
    pub sump_light: U,
    pub co2: G,
}

#[derive(Debug, Clone, Copy)]
pub struct TelemetryConfig {
    pub target_celsius: f32,
    pub ph_nominal_volts_per_ph: f32,
    pub level_stale: Duration,
    pub run_mode: RunMode,
}

#[derive(Debug, Clone, Copy, Default)]
struct Readings {
    tank: Option<f32>,
    sump: Option<f32>,
    ph_volts: Option<f32>,
    tds_volts: Option<f32>,
}

pub struct TelemetryCollector<R, C, H, S, O, W, A, K, T, P, V, U, G> {
    sources: TelemetrySources<R, C, H, O, W, A, K, T, P, V, U, G>,
    storage_sources: Vec<Arc<dyn StorageFaultSource + Send + Sync>>,
    floats: Option<Arc<dyn FloatSource + Send + Sync>>,
    drained: DrainedFeed,
    sink: S,
    config: TelemetryConfig,
    last: Readings,
}

impl<R, C, H, S, O, W, A, K, T, P, V, U, G>
    TelemetryCollector<R, C, H, S, O, W, A, K, T, P, V, U, G>
where
    R: TemperatureReader,
    C: Clock,
    H: SystemHealthProvider,
    S: TelemetrySink + ProbeVoltageSink + TemperatureSampleSink + TdsSampleSink + PhSampleSink,
    O: LightingStatusSource,
    W: WaterLevelSource,
    A: PhReader + TdsReader,
    K: CalibrationSource,
    T: HeaterStatusSource,
    P: PumpStatusSource,
    V: ReservoirStatusSource,
    U: SumpLightStatusSource,
    G: Co2StatusSource,
{
    pub fn new(
        sources: TelemetrySources<R, C, H, O, W, A, K, T, P, V, U, G>,
        sink: S,
        config: TelemetryConfig,
    ) -> Self {
        Self {
            sources,
            storage_sources: Vec::new(),
            floats: None,
            drained: DrainedFeed::default(),
            sink,
            config,
            last: Readings::default(),
        }
    }

    pub fn with_storage_sources(
        mut self,
        sources: Vec<Arc<dyn StorageFaultSource + Send + Sync>>,
    ) -> Self {
        self.storage_sources = sources;
        self
    }

    pub fn with_floats(mut self, source: Arc<dyn FloatSource + Send + Sync>) -> Self {
        self.floats = Some(source);
        self
    }

    pub fn with_drained(mut self, drained: DrainedFeed) -> Self {
        self.drained = drained;
        self
    }

    pub async fn sample(&mut self) {
        let measured_at = Instant::now();
        self.last = self.read_sensors().await;

        self.sink.publish_temperature(TemperatureSample {
            tank_celsius: self.last.tank,
            sump_celsius: self.last.sump,
            measured_at,
        });

        let calibration = self.sources.calibration.calibration();
        let snapshot = self.compose(self.last, &calibration);
        self.sink.publish_tds(TdsSample {
            ppm: snapshot.tds.ppm,
            measured_at,
        });

        self.sink.publish_ph(PhSample {
            ph: snapshot.co2.current_ph,
            measured_at,
        });
        let tds_reference_ppm = self.last.tds_volts.and_then(|volts| {
            if calibration.tds_trusted {
                return None;
            }
            tds::reference_ppm(volts, calibration.value.makeup_tank_celsius).ok()
        });
        self.sink.publish_volts(ProbeVoltagesDto {
            ph: self.last.ph_volts,
            tds: self.last.tds_volts,
            tds_reference_ppm,
            sampled_at_epoch_s: snapshot.timestamp_epoch_s,
        });
        self.sink.publish(snapshot);
    }

    pub fn republish(&self) {
        let calibration = self.sources.calibration.calibration();
        self.sink.publish(self.compose(self.last, &calibration));
    }

    async fn read_sensors(&mut self) -> Readings {
        let ph_volts = PhReader::read_volts(&mut self.sources.analog).await.ok();
        let tds_volts = TdsReader::read_volts(&mut self.sources.analog).await.ok();

        if self.sources.temperature.trigger_conversion().await.is_err() {
            return Readings {
                tank: None,
                sump: None,
                ph_volts,
                tds_volts,
            };
        }

        let tank = self
            .sources
            .temperature
            .read_temperature(TemperatureSensorRole::MainTank)
            .await
            .ok()
            .map(|t| t.as_celsius());

        let sump = self
            .sources
            .temperature
            .read_temperature(TemperatureSensorRole::Sump)
            .await
            .ok()
            .map(|t| t.as_celsius());

        Readings {
            tank,
            sump,
            ph_volts,
            tds_volts,
        }
    }

    fn compose(&self, readings: Readings, calibration: &ActiveCalibration) -> TankTelemetryDto {
        let Readings {
            tank,
            sump,
            ph_volts,
            tds_volts,
        } = readings;
        let mut dto = TankTelemetryDto::empty();
        dto.run_mode = self.config.run_mode;

        dto.timestamp_epoch_s = self.sources.clock.epoch_seconds().unwrap_or(0);

        dto.system_health.uptime_seconds = self.sources.clock.uptime_seconds();
        dto.system_health.wifi_rssi_dbm = self.sources.health.wifi_rssi_dbm();
        dto.system_health.free_heap_kb = self.sources.health.free_heap_kb();
        dto.system_health.min_free_stack_kb = Some(self.sources.health.min_free_stack_kb());
        dto.system_health.storage_records = self
            .storage_sources
            .iter()
            .flat_map(|source| source.storage_faults())
            .map(StorageRecordDto::from)
            .collect();
        dto.system_health.last_reset = self.sources.health.last_reset().map(LastResetDto::from);
        dto.system_health.watchdog = self.sources.health.watchdog();

        dto.temperature.tank_celsius = tank;
        dto.temperature.sump_celsius = sump;
        dto.temperature.sensors_healthy = tank.is_some() && sump.is_some();
        dto.temperature.available = self.sources.temperature.available();

        if calibration.ph_trusted && !self.drained.get() {
            dto.co2.current_ph = self.resolve_ph(ph_volts, sump, &calibration.value.ph);
            dto.co2.ph_electrode_health = self.electrode_health(&calibration.value.ph);
        }
        if let Some(status) = self.sources.co2.co2_status() {
            dto.co2.solenoid_open = status.open;
            dto.co2.reason = status.reason;
            dto.co2.mode = status.mode;
            dto.co2.manual_lock = status.manual_lock;
            dto.co2.ph_latched = status.ph_latch.is_some();
            dto.co2.lockout_unsaved = status.lockout_unsaved;
            dto.co2.fault = status.fault;
            dto.co2.available = true;
        }

        if let Some(reading) = self.resolve_tds(tds_volts, calibration) {
            dto.tds.ppm = Some(reading.ppm.as_ppm());
            dto.tds.ec_us_cm = Some(reading.ec_us_cm);
        }

        dto.lighting = self.sources.lighting.lighting_status();
        let now = Instant::now();
        let levels = self.sources.levels.levels().filter(|sample| {
            now.saturating_duration_since(sample.measured_at) < self.config.level_stale
        });
        if let Some(sample) = levels {
            dto.water_level = WaterLevelMetricsDto::from(&sample.levels);
            dto.ato.sump_water_low = sample.levels.sump_water_low();
            dto.ato.reservoir_empty =
                LevelConditions::from_snapshot(&sample.levels, None).reservoir_empty;
        }
        dto.water_level.expander = self.sources.levels.expander();
        dto.floats = self.floats.as_ref().map(|source| {
            let sample = source.floats().filter(|sample| {
                now.saturating_duration_since(sample.measured_at) < self.config.level_stale
            });
            FloatsMetricsDto::new(
                sample.map(|sample| sample.floats),
                self.sources.pumps.float_suspects(),
                source.expander(),
            )
        });
        dto.heaters = self.sources.heaters.heater_status();
        dto.sump_light = self.sources.sump_light.sump_light_status();
        dto.pumps = self.sources.pumps.pump_telemetry();
        dto.flood = self.sources.pumps.flood_status();
        dto.leak_detected = dto.flood.probes.is_some_and(|probes| probes.wet());
        if dto.flood.latched {
            dto.system_mode = crate::domain::metrics::SystemMode::EmergencyLockout;
        }
        dto.reservoir = self.sources.reservoir.reservoir_telemetry();
        dto.ato.pump_active =
            dto.pumps.operation_kind == Some(OperationKind::TopOff) && dto.pumps.makeup;
        dto.ato.last_fill_duration_ms = self
            .sources
            .pumps
            .last_top_off()
            .map_or(0, |record| record.refill_ran_s.saturating_mul(1000));

        dto
    }

    fn resolve_ph(
        &self,
        volts: Option<f32>,
        sump_celsius: Option<f32>,
        cal: &PhCalibration,
    ) -> Option<f32> {
        let volts = volts?;
        let celsius = sump_celsius.unwrap_or(self.config.target_celsius);

        ph::convert(volts, celsius, cal)
            .ok()
            .map(|reading| reading.value())
    }

    fn resolve_tds(
        &self,
        volts: Option<f32>,
        calibration: &ActiveCalibration,
    ) -> Option<tds::TdsReading> {
        if !calibration.tds_trusted {
            return None;
        }
        tds::convert(
            volts?,
            calibration.value.makeup_tank_celsius,
            calibration.value.tds_factor,
        )
        .ok()
    }

    fn electrode_health(&self, cal: &PhCalibration) -> Option<f32> {
        if cal.validate().is_err() || self.config.ph_nominal_volts_per_ph <= 0.0 {
            return None;
        }

        Some(cal.volts_per_ph() / self.config.ph_nominal_volts_per_ph)
    }
}

#[cfg(test)]
mod tests;
