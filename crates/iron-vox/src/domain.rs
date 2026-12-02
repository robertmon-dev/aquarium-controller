#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Telemetry {
    Fresh,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    TelemetryMissing,
    TelemetryRestored,
}

impl Notice {
    pub fn message(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "No aquarium telemetry in the last five minutes.",
            Self::TelemetryRestored => "Aquarium telemetry is arriving again.",
        }
    }
}

impl Telemetry {
    pub fn notice(self, previous: Option<Self>) -> Option<Notice> {
        match (previous, self) {
            (None | Some(Self::Fresh), Self::Missing) => Some(Notice::TelemetryMissing),
            (Some(Self::Missing), Self::Fresh) => Some(Notice::TelemetryRestored),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    pub outage_after: std::time::Duration,
    pub recovery_after: std::time::Duration,
}
