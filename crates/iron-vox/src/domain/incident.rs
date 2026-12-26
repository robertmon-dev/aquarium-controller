use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::{Alert, Boot, Fault, Notice, Subject};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncidentKind {
    TelemetryMissing,
    Leak,
    FloodLockout,
    TemperatureHigh,
    TemperatureLow,
    PhLatched,
    HeaterProbeDivergence,
    HeaterSensorFault,
    HeaterOverTemperature,
    HeaterOutputFault,
    CirculationStarved,
    ReturnHeld,
    LevelSensorsSuspect,
    ExpanderUnavailable,
    FloatTripped,
    FloatsPowerSuspect,
    FloatsUnavailable,
    FloatSensorMismatch,
    BarrelFault,
    Co2ValveFault,
    StorageFault,
    TemperatureProbeLost,
    Debug,
    ControllerRestarted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Critical,
    Warning,
    Info,
}

impl Severity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

impl IncidentKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "telemetry_missing",
            Self::Leak => "leak",
            Self::FloodLockout => "flood_lockout",
            Self::TemperatureHigh => "temperature_high",
            Self::TemperatureLow => "temperature_low",
            Self::PhLatched => "ph_latched",
            Self::HeaterProbeDivergence => "heater_probe_divergence",
            Self::HeaterSensorFault => "heater_sensor_fault",
            Self::HeaterOverTemperature => "heater_over_temperature",
            Self::HeaterOutputFault => "heater_output_fault",
            Self::CirculationStarved => "circulation_starved",
            Self::ReturnHeld => "return_held",
            Self::LevelSensorsSuspect => "level_sensors_suspect",
            Self::ExpanderUnavailable => "expander_unavailable",
            Self::FloatTripped => "float_tripped",
            Self::FloatsPowerSuspect => "floats_power_suspect",
            Self::FloatsUnavailable => "floats_unavailable",
            Self::FloatSensorMismatch => "float_sensor_mismatch",
            Self::BarrelFault => "barrel_fault",
            Self::Co2ValveFault => "co2_valve_fault",
            Self::StorageFault => "storage_fault",
            Self::TemperatureProbeLost => "temperature_probe_lost",
            Self::Debug => "debug",
            Self::ControllerRestarted => "controller_restarted",
        }
    }

    pub fn opened_by(notice: Notice) -> Option<Self> {
        match notice {
            Notice::TelemetryMissing => Some(Self::TelemetryMissing),
            Notice::LeakDetected => Some(Self::Leak),
            Notice::FloodLockout => Some(Self::FloodLockout),
            Notice::TemperatureHigh => Some(Self::TemperatureHigh),
            Notice::TemperatureLow => Some(Self::TemperatureLow),
            Notice::PhLatched => Some(Self::PhLatched),
            Notice::HeaterProbeDivergence => Some(Self::HeaterProbeDivergence),
            Notice::HeaterSensorFault => Some(Self::HeaterSensorFault),
            Notice::HeaterOverTemperature => Some(Self::HeaterOverTemperature),
            Notice::HeaterOutputFault => Some(Self::HeaterOutputFault),
            Notice::CirculationStarved => Some(Self::CirculationStarved),
            Notice::ReturnHeld => Some(Self::ReturnHeld),
            Notice::LevelSensorsSuspect => Some(Self::LevelSensorsSuspect),
            Notice::ExpanderUnavailable => Some(Self::ExpanderUnavailable),
            Notice::FloatTripped => Some(Self::FloatTripped),
            Notice::FloatsPowerSuspect => Some(Self::FloatsPowerSuspect),
            Notice::FloatsUnavailable => Some(Self::FloatsUnavailable),
            Notice::FloatSensorMismatch => Some(Self::FloatSensorMismatch),
            Notice::BarrelFault => Some(Self::BarrelFault),
            Notice::Co2ValveFault => Some(Self::Co2ValveFault),
            Notice::StorageFault => Some(Self::StorageFault),
            Notice::TemperatureProbeLost => Some(Self::TemperatureProbeLost),
            Notice::DebugEntered => Some(Self::Debug),
            Notice::TelemetryRestored
            | Notice::LeakCleared
            | Notice::FloodLockoutReleased
            | Notice::TemperatureNormal
            | Notice::HeaterRecovered
            | Notice::DebugLeft
            | Notice::DebugReminder
            | Notice::ControllerRestarted => None,
        }
    }

    pub fn fault_notice(self) -> Option<Notice> {
        match self {
            Self::HeaterProbeDivergence => Some(Notice::HeaterProbeDivergence),
            Self::HeaterSensorFault => Some(Notice::HeaterSensorFault),
            Self::HeaterOverTemperature => Some(Notice::HeaterOverTemperature),
            Self::HeaterOutputFault => Some(Notice::HeaterOutputFault),
            Self::CirculationStarved => Some(Notice::CirculationStarved),
            Self::ReturnHeld => Some(Notice::ReturnHeld),
            Self::LevelSensorsSuspect => Some(Notice::LevelSensorsSuspect),
            Self::ExpanderUnavailable => Some(Notice::ExpanderUnavailable),
            Self::FloatTripped => Some(Notice::FloatTripped),
            Self::FloatsPowerSuspect => Some(Notice::FloatsPowerSuspect),
            Self::FloatsUnavailable => Some(Notice::FloatsUnavailable),
            Self::FloatSensorMismatch => Some(Notice::FloatSensorMismatch),
            Self::BarrelFault => Some(Notice::BarrelFault),
            Self::Co2ValveFault => Some(Notice::Co2ValveFault),
            Self::StorageFault => Some(Notice::StorageFault),
            Self::TemperatureProbeLost => Some(Notice::TemperatureProbeLost),
            Self::TelemetryMissing
            | Self::Leak
            | Self::FloodLockout
            | Self::TemperatureHigh
            | Self::TemperatureLow
            | Self::PhLatched
            | Self::Debug
            | Self::ControllerRestarted => None,
        }
    }

    pub fn severity(self) -> Severity {
        match self {
            Self::Leak
            | Self::FloodLockout
            | Self::HeaterProbeDivergence
            | Self::HeaterOverTemperature
            | Self::HeaterOutputFault
            | Self::CirculationStarved
            | Self::FloatTripped
            | Self::FloatsPowerSuspect
            | Self::Co2ValveFault => Severity::Critical,
            Self::TelemetryMissing
            | Self::TemperatureHigh
            | Self::TemperatureLow
            | Self::PhLatched
            | Self::HeaterSensorFault
            | Self::ReturnHeld
            | Self::LevelSensorsSuspect
            | Self::ExpanderUnavailable
            | Self::FloatsUnavailable
            | Self::FloatSensorMismatch
            | Self::BarrelFault
            | Self::StorageFault
            | Self::TemperatureProbeLost
            | Self::ControllerRestarted => Severity::Warning,
            Self::Debug => Severity::Info,
        }
    }

    pub fn tracks_peak(self) -> bool {
        matches!(self, Self::TemperatureHigh | Self::TemperatureLow)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IncidentKey {
    pub kind: IncidentKind,
    pub subject: Option<Subject>,
}

impl IncidentKey {
    pub const fn plain(kind: IncidentKind) -> Self {
        Self {
            kind,
            subject: None,
        }
    }

    pub fn of(fault: Fault) -> Option<Self> {
        IncidentKind::opened_by(fault.notice).map(|kind| Self {
            kind,
            subject: fault.subject,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Open(IncidentKey),
    Momentary(IncidentKey),
    Close(&'static [IncidentKind]),
    End(IncidentKey),
    Attach(IncidentKind),
    None,
}

impl Notice {
    pub fn effect(self, subject: Option<Subject>) -> Effect {
        match self {
            Self::TelemetryRestored => Effect::Close(&[IncidentKind::TelemetryMissing]),
            Self::LeakCleared => Effect::End(IncidentKey {
                kind: IncidentKind::Leak,
                subject,
            }),
            Self::TemperatureNormal => {
                Effect::Close(&[IncidentKind::TemperatureHigh, IncidentKind::TemperatureLow])
            }
            Self::FloodLockoutReleased => Effect::Close(&[IncidentKind::FloodLockout]),
            Self::DebugLeft => Effect::Close(&[IncidentKind::Debug]),
            Self::DebugReminder => Effect::Attach(IncidentKind::Debug),
            Self::HeaterRecovered => Effect::None,
            Self::ControllerRestarted => Effect::Momentary(IncidentKey {
                kind: IncidentKind::ControllerRestarted,
                subject,
            }),
            Self::TelemetryMissing
            | Self::LeakDetected
            | Self::FloodLockout
            | Self::TemperatureHigh
            | Self::TemperatureLow
            | Self::PhLatched
            | Self::HeaterProbeDivergence
            | Self::HeaterSensorFault
            | Self::HeaterOverTemperature
            | Self::HeaterOutputFault
            | Self::CirculationStarved
            | Self::ReturnHeld
            | Self::LevelSensorsSuspect
            | Self::ExpanderUnavailable
            | Self::FloatTripped
            | Self::FloatsPowerSuspect
            | Self::FloatsUnavailable
            | Self::FloatSensorMismatch
            | Self::BarrelFault
            | Self::Co2ValveFault
            | Self::StorageFault
            | Self::TemperatureProbeLost
            | Self::DebugEntered => IncidentKind::opened_by(self).map_or(Effect::None, |kind| {
                Effect::Open(IncidentKey { kind, subject })
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LastReading {
    pub at: SystemTime,
    pub celsius: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occurrence {
    Raised {
        alert: Alert,
        last: Option<LastReading>,
    },
    Booted(Boot),
    Ended(IncidentKey),
    Peak(IncidentKey, f32),
}

impl Occurrence {
    pub fn raised(self) -> Option<Alert> {
        match self {
            Self::Raised { alert, .. } => Some(alert),
            Self::Booted(boot) => boot.alert(),
            _ => None,
        }
    }
}

impl From<Alert> for Occurrence {
    fn from(alert: Alert) -> Self {
        Self::Raised { alert, last: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenIncident {
    pub key: IncidentKey,
    pub elapsed: Duration,
    pub peak: Option<f32>,
}
