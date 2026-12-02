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

#[derive(Clone, Copy, serde::Serialize)]
pub struct NotificationSettings {
    pub telemetry_missing: bool,
    pub telemetry_restored: bool,
}

impl NotificationSettings {
    pub fn enabled(self, notice: Notice) -> bool {
        match notice {
            Notice::TelemetryMissing => self.telemetry_missing,
            Notice::TelemetryRestored => self.telemetry_restored,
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
