use std::time::Duration;

use serde::{Deserialize, Serialize};

const LATE_AFTER: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    TelemetryMissing,
    TelemetryRestored,
    LeakDetected,
    LeakCleared,
    TemperatureHigh,
    TemperatureLow,
    TemperatureNormal,
    PhLatched,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    TelemetryMissing,
    TelemetryRestored,
    Leak,
    Temperature,
    PhLatch,
}

impl Topic {
    pub const ALL: [Self; 5] = [
        Self::TelemetryMissing,
        Self::TelemetryRestored,
        Self::Leak,
        Self::Temperature,
        Self::PhLatch,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "telemetry_missing",
            Self::TelemetryRestored => "telemetry_restored",
            Self::Leak => "leak",
            Self::Temperature => "temperature",
            Self::PhLatch => "ph_latch",
        }
    }
}

impl Notice {
    pub fn topic(self) -> Topic {
        match self {
            Self::TelemetryMissing => Topic::TelemetryMissing,
            Self::TelemetryRestored => Topic::TelemetryRestored,
            Self::LeakDetected | Self::LeakCleared => Topic::Leak,
            Self::TemperatureHigh | Self::TemperatureLow | Self::TemperatureNormal => {
                Topic::Temperature
            }
            Self::PhLatched => Topic::PhLatch,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "telemetry missing",
            Self::TelemetryRestored => "telemetry restored",
            Self::LeakDetected => "leak detected",
            Self::LeakCleared => "leak cleared",
            Self::TemperatureHigh => "water too warm",
            Self::TemperatureLow => "water too cold",
            Self::TemperatureNormal => "temperature back in range",
            Self::PhLatched => "pH latch tripped",
        }
    }

    fn sentence(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "No recent aquarium telemetry",
            Self::TelemetryRestored => "Aquarium telemetry is arriving again",
            Self::LeakDetected => "Leak detected at the aquarium",
            Self::LeakCleared => "The aquarium leak alarm has cleared",
            Self::TemperatureHigh => "Aquarium water is too warm",
            Self::TemperatureLow => "Aquarium water is too cold",
            Self::TemperatureNormal => "Aquarium water temperature is back in range",
            Self::PhLatched => "CO2 stopped: the pH safety latch tripped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alert {
    pub notice: Notice,
    pub celsius: Option<f32>,
}

impl Alert {
    pub fn message(self) -> String {
        match self.celsius {
            Some(celsius) => format!("{}: {celsius:.1} C.", self.notice.sentence()),
            None => format!("{}.", self.notice.sentence()),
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
        }
    }
}
