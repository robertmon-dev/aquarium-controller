use serde::{Deserialize, Serialize};

use super::co2::{Co2Fault, Co2Mode, Co2Reason};
use super::heater::HeatersStatus;
use super::lighting::ChannelLevels;
use super::pump::PumpsTelemetry;
use super::reservoir::ReservoirTelemetry;
use crate::domain::storage::StorageRecordDto;
use crate::domain::supervision::{LastResetDto, WatchdogDto};
use crate::domain::water::{ExpanderStatus, WaterLevelRole, WaterLevelSnapshot, WaterLevelState};

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct WaterTemperature(f32);

impl WaterTemperature {
    pub const MIN_SAFE_CELSIUS: f32 = 24.0;
    pub const MAX_SAFE_CELSIUS: f32 = 31.0;
    pub const POWER_ON_RESET_CELSIUS: f32 = 85.0;

    pub const MIN_PLAUSIBLE_CELSIUS: f32 = -10.0;
    pub const MAX_PLAUSIBLE_CELSIUS: f32 = 80.0;

    pub fn new(celsius: f32) -> Result<Self, &'static str> {
        if celsius.is_nan() {
            return Err("Temperature reading is NaN");
        }

        if (celsius - Self::POWER_ON_RESET_CELSIUS).abs() < f32::EPSILON {
            return Err("DS18B20 power-on reset value detected (85.0\u{b0}C)");
        }

        if !(Self::MIN_PLAUSIBLE_CELSIUS..=Self::MAX_PLAUSIBLE_CELSIUS).contains(&celsius) {
            return Err("Temperature reading is physically implausible");
        }

        Ok(Self(celsius))
    }

    #[inline]
    pub fn as_celsius(&self) -> f32 {
        self.0
    }

    #[inline]
    pub fn is_within_safe_range(&self) -> bool {
        (Self::MIN_SAFE_CELSIUS..=Self::MAX_SAFE_CELSIUS).contains(&self.0)
    }
}

impl fmt::Display for WaterTemperature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.2} °C", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Ph(f32);

impl Ph {
    pub const MIN: f32 = 0.0;
    pub const MAX: f32 = 14.0;

    pub fn new(value: f32) -> Result<Self, &'static str> {
        if !value.is_finite() {
            return Err("pH reading is not a finite number");
        }

        if !(Self::MIN..=Self::MAX).contains(&value) {
            return Err("pH reading is outside the 0-14 scale");
        }

        Ok(Self(value))
    }

    #[inline]
    pub fn value(&self) -> f32 {
        self.0
    }
}

impl fmt::Display for Ph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.2} pH", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Tds(f32);

impl Tds {
    pub const MIN_PPM: f32 = 0.0;
    pub const RATED_MAX_PPM: f32 = 1000.0;
    pub const MAX_PLAUSIBLE_PPM: f32 = 1200.0;

    pub fn new(ppm: f32) -> Result<Self, &'static str> {
        if !ppm.is_finite() {
            return Err("TDS reading is not a finite number");
        }

        if !(Self::MIN_PPM..=Self::MAX_PLAUSIBLE_PPM).contains(&ppm) {
            return Err("TDS reading is outside the plausible range of the board");
        }

        Ok(Self(ppm))
    }

    #[inline]
    pub fn as_ppm(&self) -> f32 {
        self.0
    }

    #[inline]
    pub fn is_within_rated_range(&self) -> bool {
        self.0 <= Self::RATED_MAX_PPM
    }
}

impl fmt::Display for Tds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.0} ppm", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum LightingProfile {
    Off,
    Sunrise,
    Daylight,
    Sunset,
    Moonlight,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum SystemMode {
    Normal,
    Maintenance,
    EmergencyLockout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum RunMode {
    #[default]
    Normal,
    Debug,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct TankTelemetryDto {
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub timestamp_epoch_s: u64,
    pub system_mode: SystemMode,
    pub system_health: SystemHealthDto,

    pub temperature: TemperatureMetricsDto,
    pub filtration: FiltrationMetricsDto,
    pub co2: Co2MetricsDto,
    pub tds: TdsMetricsDto,
    pub ato: AtoMetricsDto,
    pub lighting: LightingMetricsDto,
    pub water_level: WaterLevelMetricsDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub floats: Option<crate::domain::floats::FloatsMetricsDto>,
    pub heaters: HeatersStatus,
    pub pumps: PumpsTelemetry,
    #[serde(default)]
    #[cfg_attr(
        feature = "ts-export",
        ts(optional, as = "Option<crate::domain::sump_light::SumpLightStatus>")
    )]
    pub sump_light: crate::domain::sump_light::SumpLightStatus,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<ReservoirTelemetry>"))]
    pub reservoir: ReservoirTelemetry,
    #[serde(default)]
    #[cfg_attr(
        feature = "ts-export",
        ts(optional, as = "Option<crate::domain::flood::FloodStatus>")
    )]
    pub flood: crate::domain::flood::FloodStatus,
    pub leak_detected: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<RunMode>"))]
    pub run_mode: RunMode,
}

impl TankTelemetryDto {
    pub fn empty() -> Self {
        Self {
            timestamp_epoch_s: 0,
            system_mode: SystemMode::Normal,
            system_health: SystemHealthDto {
                uptime_seconds: 0,
                wifi_rssi_dbm: None,
                free_heap_kb: 0,
                min_free_stack_kb: None,
                storage_records: Vec::new(),
                last_reset: None,
                watchdog: None,
            },
            temperature: TemperatureMetricsDto {
                tank_celsius: None,
                sump_celsius: None,
                sensors_healthy: false,
                available: true,
            },
            filtration: FiltrationMetricsDto {
                flow_rate_lph: None,
                flow_ok: false,
                filter_relay_active: false,
            },
            co2: Co2MetricsDto {
                solenoid_open: false,
                current_ph: None,
                ph_electrode_health: None,
                reason: None,
                mode: Co2Mode::Auto,
                manual_lock: false,
                ph_latched: false,
                lockout_unsaved: false,
                fault: None,
                available: false,
            },
            tds: TdsMetricsDto {
                ppm: None,
                ec_us_cm: None,
            },
            ato: AtoMetricsDto {
                sump_water_low: false,
                reservoir_empty: false,
                pump_active: false,
                last_fill_duration_ms: 0,
            },
            lighting: LightingMetricsDto::UNAVAILABLE,
            water_level: WaterLevelMetricsDto::UNAVAILABLE,
            floats: None,
            heaters: HeatersStatus::UNAVAILABLE,
            pumps: PumpsTelemetry::UNAVAILABLE,
            sump_light: crate::domain::sump_light::SumpLightStatus::UNAVAILABLE,
            reservoir: ReservoirTelemetry::UNAVAILABLE,
            flood: Default::default(),
            leak_detected: false,
            run_mode: RunMode::Normal,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct TemperatureMetricsDto {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub tank_celsius: Option<f32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub sump_celsius: Option<f32>,
    pub sensors_healthy: bool,

    #[serde(default = "assumed_available")]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct FiltrationMetricsDto {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub flow_rate_lph: Option<f32>,
    pub flow_ok: bool,
    pub filter_relay_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct Co2MetricsDto {
    pub solenoid_open: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current_ph: Option<f32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ph_electrode_health: Option<f32>,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub reason: Option<Co2Reason>,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<Co2Mode>"))]
    pub mode: Co2Mode,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub manual_lock: bool,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub ph_latched: bool,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub lockout_unsaved: bool,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub fault: Option<Co2Fault>,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub available: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct ProbeVoltagesDto {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ph: Option<f32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub tds: Option<f32>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub tds_reference_ppm: Option<f32>,

    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub sampled_at_epoch_s: u64,
}

impl ProbeVoltagesDto {
    pub const NEVER_SAMPLED: Self = Self {
        ph: None,
        tds: None,
        tds_reference_ppm: None,
        sampled_at_epoch_s: 0,
    };
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct TdsMetricsDto {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ppm: Option<f32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ec_us_cm: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct AtoMetricsDto {
    pub sump_water_low: bool,
    pub reservoir_empty: bool,
    pub pump_active: bool,
    pub last_fill_duration_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct SystemHealthDto {
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub uptime_seconds: u64,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub wifi_rssi_dbm: Option<i8>,
    pub free_heap_kb: u32,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub min_free_stack_kb: Option<u32>,
    #[serde(default)]
    #[cfg_attr(
        feature = "ts-export",
        ts(optional, as = "Option<Vec<StorageRecordDto>>")
    )]
    pub storage_records: Vec<StorageRecordDto>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub last_reset: Option<LastResetDto>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub watchdog: Option<WatchdogDto>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct WaterLevelEntryDto {
    pub wet: bool,
    pub faulty: bool,
}

impl WaterLevelEntryDto {
    pub const UNKNOWN: Self = Self {
        wet: false,
        faulty: false,
    };
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct WaterLevelMetricsDto {
    pub sump_mechanical: WaterLevelEntryDto,
    pub sump_biological: WaterLevelEntryDto,
    pub sump_pump: WaterLevelEntryDto,
    pub main_tank: WaterLevelEntryDto,
    pub sump_reserve: WaterLevelEntryDto,
    pub sump_return_level: WaterLevelEntryDto,
    pub reservoir_ready: WaterLevelEntryDto,
    pub reservoir_full: WaterLevelEntryDto,
    pub sensors_healthy: bool,

    #[serde(default = "assumed_available")]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub available: bool,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub expander: Option<ExpanderStatus>,
}

const fn assumed_available() -> bool {
    true
}

impl WaterLevelMetricsDto {
    pub const UNAVAILABLE: Self = Self {
        sump_mechanical: WaterLevelEntryDto::UNKNOWN,
        sump_biological: WaterLevelEntryDto::UNKNOWN,
        sump_pump: WaterLevelEntryDto::UNKNOWN,
        main_tank: WaterLevelEntryDto::UNKNOWN,
        sump_reserve: WaterLevelEntryDto::UNKNOWN,
        sump_return_level: WaterLevelEntryDto::UNKNOWN,
        reservoir_ready: WaterLevelEntryDto::UNKNOWN,
        reservoir_full: WaterLevelEntryDto::UNKNOWN,
        sensors_healthy: false,
        available: false,
        expander: None,
    };
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct LightingScheduleDto {
    pub month: u8,
    pub step_minutes: u16,
    pub red_pct: Vec<u8>,
    pub green_pct: Vec<u8>,
    pub blue_pct: Vec<u8>,
    pub white_pct: Vec<u8>,
}

impl From<&WaterLevelSnapshot> for WaterLevelMetricsDto {
    fn from(snapshot: &WaterLevelSnapshot) -> Self {
        let entry = |role: WaterLevelRole| {
            let reading = snapshot.get(role);
            WaterLevelEntryDto {
                wet: reading.state == WaterLevelState::Wet,
                faulty: reading.faulty,
            }
        };

        Self {
            sump_mechanical: entry(WaterLevelRole::SumpMechanical),
            sump_biological: entry(WaterLevelRole::SumpBiological),
            sump_pump: entry(WaterLevelRole::SumpPump),
            main_tank: entry(WaterLevelRole::MainTank),
            sump_reserve: entry(WaterLevelRole::SumpReserve),
            sump_return_level: entry(WaterLevelRole::SumpReturnLevel),
            reservoir_ready: entry(WaterLevelRole::ReservoirReady),
            reservoir_full: entry(WaterLevelRole::ReservoirFull),
            sensors_healthy: snapshot.all_healthy(),
            available: true,
            expander: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct LightingMetricsDto {
    pub profile: LightingProfile,
    pub channels: ChannelLevels,
    pub override_active: bool,
    pub available: bool,
}

impl LightingMetricsDto {
    pub const UNAVAILABLE: Self = Self {
        profile: LightingProfile::Off,
        channels: ChannelLevels::OFF,
        override_active: false,
        available: false,
    };

    pub const fn scheduled(profile: LightingProfile, channels: ChannelLevels) -> Self {
        Self {
            profile,
            channels,
            override_active: false,
            available: true,
        }
    }
}

#[cfg(test)]
mod tests;
