use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Fault, Subject};

const LATE_AFTER: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    TelemetryMissing,
    TelemetryRestored,
    LeakDetected,
    LeakCleared,
    FloodLockout,
    FloodLockoutReleased,
    TemperatureHigh,
    TemperatureLow,
    TemperatureNormal,
    PhLatched,
    HeaterProbeDivergence,
    HeaterSensorFault,
    HeaterOverTemperature,
    HeaterOutputFault,
    HeaterRecovered,
    TemperatureProbeLost,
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
    DebugEntered,
    DebugLeft,
    DebugReminder,
    ControllerRestarted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    TelemetryMissing,
    TelemetryRestored,
    Leak,
    Temperature,
    PhLatch,
    Heaters,
    Water,
    Automation,
    Storage,
    Debug,
    Restarts,
}

impl Topic {
    pub const ALL: [Self; 11] = [
        Self::TelemetryMissing,
        Self::TelemetryRestored,
        Self::Leak,
        Self::Temperature,
        Self::PhLatch,
        Self::Heaters,
        Self::Water,
        Self::Automation,
        Self::Storage,
        Self::Debug,
        Self::Restarts,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "telemetry_missing",
            Self::TelemetryRestored => "telemetry_restored",
            Self::Leak => "leak",
            Self::Temperature => "temperature",
            Self::PhLatch => "ph_latch",
            Self::Heaters => "heaters",
            Self::Water => "water",
            Self::Automation => "automation",
            Self::Storage => "storage",
            Self::Debug => "debug",
            Self::Restarts => "restarts",
        }
    }
}

impl Notice {
    pub fn topic(self) -> Topic {
        match self {
            Self::TelemetryMissing => Topic::TelemetryMissing,
            Self::TelemetryRestored => Topic::TelemetryRestored,
            Self::LeakDetected
            | Self::LeakCleared
            | Self::FloodLockout
            | Self::FloodLockoutReleased => Topic::Leak,
            Self::TemperatureHigh
            | Self::TemperatureLow
            | Self::TemperatureNormal
            | Self::TemperatureProbeLost => Topic::Temperature,
            Self::PhLatched => Topic::PhLatch,
            Self::HeaterProbeDivergence
            | Self::HeaterSensorFault
            | Self::HeaterOverTemperature
            | Self::HeaterOutputFault
            | Self::HeaterRecovered => Topic::Heaters,
            Self::CirculationStarved
            | Self::ReturnHeld
            | Self::LevelSensorsSuspect
            | Self::ExpanderUnavailable
            | Self::FloatTripped
            | Self::FloatsPowerSuspect
            | Self::FloatsUnavailable
            | Self::FloatSensorMismatch => Topic::Water,
            Self::BarrelFault | Self::Co2ValveFault => Topic::Automation,
            Self::StorageFault => Topic::Storage,
            Self::DebugEntered | Self::DebugLeft | Self::DebugReminder => Topic::Debug,
            Self::ControllerRestarted => Topic::Restarts,
        }
    }

    pub fn is_heater_fault(self) -> bool {
        matches!(
            self,
            Self::HeaterProbeDivergence
                | Self::HeaterSensorFault
                | Self::HeaterOverTemperature
                | Self::HeaterOutputFault
        )
    }

    pub fn waits_to_be_sure(self) -> bool {
        self.is_heater_fault()
            || matches!(
                self,
                Self::TemperatureProbeLost
                    | Self::CirculationStarved
                    | Self::ExpanderUnavailable
                    | Self::FloatsUnavailable
            )
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "telemetry missing",
            Self::TelemetryRestored => "telemetry restored",
            Self::LeakDetected => "leak detected",
            Self::LeakCleared => "leak cleared",
            Self::FloodLockout => "pumps locked out",
            Self::FloodLockoutReleased => "pump lockout released",
            Self::TemperatureHigh => "water too warm",
            Self::TemperatureLow => "water too cold",
            Self::TemperatureNormal => "temperature back in range",
            Self::PhLatched => "pH latch tripped",
            Self::HeaterProbeDivergence => "heater probes disagree",
            Self::HeaterSensorFault => "heater probe lost",
            Self::HeaterOverTemperature => "heater cut off",
            Self::HeaterOutputFault => "heater output failed",
            Self::HeaterRecovered => "heater working again",
            Self::TemperatureProbeLost => "temperature probe not responding",
            Self::CirculationStarved => "return pump running dry",
            Self::ReturnHeld => "return pump held off",
            Self::LevelSensorsSuspect => "water level sensors implausible",
            Self::ExpanderUnavailable => "level expander not responding",
            Self::FloatTripped => "float switch tripped",
            Self::FloatsPowerSuspect => "float switches lost power",
            Self::FloatsUnavailable => "float switches not readable",
            Self::FloatSensorMismatch => "level sensor contradicts a float",
            Self::BarrelFault => "barrel fill fault",
            Self::Co2ValveFault => "CO2 valve fault",
            Self::StorageFault => "controller storage fault",
            Self::DebugEntered => "controller in Debug mode",
            Self::DebugLeft => "controller back in Normal mode",
            Self::DebugReminder => "controller still in Debug mode",
            Self::ControllerRestarted => "controller restarted",
        }
    }

    fn sentence(self, subject: Option<Subject>) -> String {
        let name = subject.as_ref().map_or("", Subject::as_str);
        let heater = match name {
            "tank" => "Tank heater",
            "sump" => "Sump heater",
            _ => "Heater",
        };
        let fixed = match self {
            Self::TelemetryMissing => "No recent aquarium telemetry",
            Self::TelemetryRestored => "Aquarium telemetry is arriving again",
            Self::LeakDetected => match name {
                "under_reservoir" => "Flood under the barrel at the aquarium",
                "under_sump" => "Flood under the sump at the aquarium",
                _ => "Leak detected at the aquarium",
            },
            Self::LeakCleared => match name {
                "under_reservoir" => "The floor under the barrel is dry again",
                "under_sump" => "The floor under the sump is dry again",
                _ => "The aquarium leak alarm has cleared",
            },
            Self::FloodLockout => {
                "Pumps locked out after a flood: check the floor, then release the lockout on the dashboard"
            }
            Self::FloodLockoutReleased => "The pump lockout after the flood has been released",
            Self::TemperatureHigh => "Aquarium water is too warm",
            Self::TemperatureLow => "Aquarium water is too cold",
            Self::TemperatureNormal => "Aquarium water temperature is back in range",
            Self::PhLatched => "CO2 stopped: the pH safety latch tripped",
            Self::HeaterProbeDivergence => "Heaters stopped: the two temperature probes disagree",
            Self::HeaterSensorFault => {
                return format!("{heater} stopped: its temperature probe is not reading")
            }
            Self::HeaterOverTemperature => {
                return format!("{heater} cut off at the cutoff temperature")
            }
            Self::HeaterOutputFault => return format!("{heater} output could not be driven"),
            Self::HeaterRecovered if subject.is_none() => "Heaters are working again",
            Self::HeaterRecovered => return format!("{heater} is working again"),
            Self::TemperatureProbeLost => {
                return match name {
                    "tank" => "The tank temperature probe is not responding".to_owned(),
                    "sump" => "The sump temperature probe is not responding".to_owned(),
                    _ => "Neither temperature probe is responding (1-Wire bus)".to_owned(),
                }
            }
            Self::CirculationStarved => "The return pump is running dry",
            Self::ReturnHeld => "The return pump is held off after a water drain",
            Self::LevelSensorsSuspect => {
                "Water level readings are implausible, the pumps do not trust them"
            }
            Self::ExpanderUnavailable => "The water level sensor expander is not responding",
            Self::FloatTripped => return format!("The {} float switch tripped", float_name(name)),
            Self::FloatsPowerSuspect => {
                "All four float switches read tripped, their 24 V supply is probably off"
            }
            Self::FloatsUnavailable => {
                "The float switch expander is not responding, water changes are refused"
            }
            Self::FloatSensorMismatch => {
                return format!("Level sensor {name} contradicts its float switch")
            }
            Self::BarrelFault => return format!("Barrel filling stopped on a fault ({name})"),
            Self::Co2ValveFault => "The CO2 valve output could not be driven",
            Self::StorageFault => {
                return format!("Controller storage record {name} cannot be used")
            }
            Self::DebugEntered => {
                "Controller is in Debug mode: circulation, heaters and CO2 are not controlled"
            }
            Self::DebugLeft => "Controller is back in Normal mode",
            Self::ControllerRestarted => return restart_sentence(name),
            Self::DebugReminder => {
                return format!(
                    "Controller is still in Debug mode, for {}",
                    lasted(name.parse().unwrap_or(0))
                )
            }
        };
        fixed.to_owned()
    }
}

fn restart_sentence(cause: &str) -> String {
    let (reason, stalled) = match cause.split_once(':') {
        Some((reason, stalled)) => (reason, Some(stalled)),
        None => (cause, None),
    };
    match (reason, stalled) {
        ("task_watchdog", Some("main")) => {
            "The controller restarted: the main task stopped responding".to_owned()
        }
        ("task_watchdog", Some(stalled)) => format!(
            "The controller restarted: the {} loop stopped responding",
            loop_name(stalled)
        ),
        ("task_watchdog", None) => {
            "The controller restarted: the watchdog thread stopped responding".to_owned()
        }
        ("interrupt_watchdog" | "other_watchdog", _) => {
            "The controller restarted: a hardware watchdog fired".to_owned()
        }
        ("panic", _) => "The controller restarted after a firmware panic".to_owned(),
        ("brownout", _) => "The controller restarted after a supply voltage drop".to_owned(),
        _ => "The controller restarted unexpectedly".to_owned(),
    }
}

fn loop_name(stalled: &str) -> String {
    match stalled {
        "co2" => "CO2".to_owned(),
        "reservoir" => "barrel".to_owned(),
        "levels" => "water level".to_owned(),
        other => other.replace('_', " "),
    }
}

fn float_name(role: &str) -> &str {
    match role {
        "sump_min" => "sump minimum",
        "sump_max" => "sump maximum",
        "reservoir_min" => "barrel minimum",
        "reservoir_max" => "barrel maximum",
        other => other,
    }
}

fn lasted(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alert {
    pub notice: Notice,
    pub celsius: Option<f32>,
    pub subject: Option<Subject>,
    pub debug: bool,
}

impl Alert {
    pub fn message(self) -> String {
        let sentence = self.notice.sentence(self.subject);
        match self.celsius {
            Some(celsius) => format!("{sentence}: {celsius:.1} C."),
            None => format!("{sentence}."),
        }
    }

    pub fn message_after(self, waited: Duration) -> String {
        let message = self.message();
        if waited < LATE_AFTER {
            return message;
        }
        let minutes = waited.as_secs() / 60;
        match (minutes / 60, minutes % 60) {
            (0, minutes) => format!("{message} Raised {minutes} min ago."),
            (hours, minutes) => format!("{message} Raised {hours} h {minutes} min ago."),
        }
    }
}

impl From<Notice> for Alert {
    fn from(notice: Notice) -> Self {
        Self {
            notice,
            celsius: None,
            subject: None,
            debug: false,
        }
    }
}

impl From<Fault> for Alert {
    fn from(fault: Fault) -> Self {
        Self {
            notice: fault.notice,
            celsius: None,
            subject: fault.subject,
            debug: false,
        }
    }
}
