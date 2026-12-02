use serde::{Deserialize, Serialize};

use crate::domain::Notice;

pub const MAIL_JOB: &str = "send-alert";
pub const MAIL_QUEUE: &str = "iron-vox-mail";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationChannel {
    Email,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationDto {
    pub kind: Notice,
    pub channel: NotificationChannel,
}

impl NotificationDto {
    pub fn email(kind: Notice) -> Self {
        Self {
            kind,
            channel: NotificationChannel::Email,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationPreferenceDto {
    pub kind: Notice,
    pub channel: NotificationChannel,
    pub enabled: bool,
}

// Older jobs may already be waiting in Redis when the observer is upgraded.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum QueuedNotification {
    Typed(NotificationDto),
    Legacy(Notice),
}

impl QueuedNotification {
    pub fn kind(self) -> Notice {
        match self {
            Self::Typed(dto) => dto.kind,
            Self::Legacy(kind) => kind,
        }
    }
}

#[cfg(test)]
mod tests;
