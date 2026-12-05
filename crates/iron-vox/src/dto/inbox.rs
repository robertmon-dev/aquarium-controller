use serde::{Deserialize, Serialize};

use crate::domain::{Notice, Subject};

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
pub struct InboxEntryDto {
    pub id: i64,
    pub created_at_epoch_s: i64,
    pub kind: Notice,
    pub celsius: Option<f32>,
    pub subject: Option<Subject>,
    pub run_mode: RunMode,
    pub status: NotificationStatus,
}

#[derive(Serialize)]
pub struct InboxDto {
    pub unread: i64,
    pub items: Vec<InboxEntryDto>,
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
