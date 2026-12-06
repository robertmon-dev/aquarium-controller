use serde::{Deserialize, Serialize};

use crate::domain::{IncidentKind, Severity, Subject};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, sqlx::Type)]
#[sqlx(type_name = "notification_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum NotificationStatus {
    Unread,
    Read,
    Archived,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunMode {
    Normal,
    Debug,
}

impl RunMode {
    pub const fn from_debug(debug: bool) -> Self {
        if debug {
            Self::Debug
        } else {
            Self::Normal
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Debug => "debug",
        }
    }
}

#[derive(Clone, Serialize)]
pub struct IncidentDto {
    pub id: i64,
    pub kind: IncidentKind,
    pub subject: Option<Subject>,
    pub severity: Severity,
    pub run_mode: RunMode,
    pub started_at_epoch_s: i64,
    pub ended_at_epoch_s: Option<i64>,
    pub end_known: bool,
    pub peak_celsius: Option<f32>,
    pub last_reading_at_epoch_s: Option<i64>,
    pub last_celsius: Option<f32>,
    pub status: NotificationStatus,
}

#[derive(Serialize)]
pub struct IncidentsDto {
    pub unread: i64,
    pub active: Vec<IncidentDto>,
    pub history: Vec<IncidentDto>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusChangeDto {
    pub status: NotificationStatus,
}

#[derive(Serialize)]
pub struct ReadAllDto {
    pub updated: u64,
}
