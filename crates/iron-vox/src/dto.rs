use serde::{Deserialize, Serialize};

use crate::domain::Notice;

pub const MAIL_JOB: &str = "send-alert";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum NotificationChannel {
    Email,
    Sms,
    MobilePush,
    WebPush,
}

impl NotificationChannel {
    pub fn queue(self) -> &'static str {
        match self {
            Self::Email => "iron-vox-mail",
            Self::Sms => "iron-vox-sms",
            Self::MobilePush | Self::WebPush => "iron-vox-push",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_id: Option<i64>,
    pub kind: Notice,
    pub channel: NotificationChannel,
}

impl NotificationDto {
    pub fn email(kind: Notice) -> Self {
        Self {
            subscription_id: None,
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

#[derive(Serialize)]
pub struct NotificationPreferenceViewDto {
    pub kind: Notice,
    pub channel: NotificationChannel,
    pub enabled: bool,
    pub available: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum QueuedNotification {
    Typed(NotificationDto),
    Legacy(Notice),
}

impl QueuedNotification {
    pub fn into_dto(self) -> NotificationDto {
        match self {
            Self::Typed(dto) => dto,
            Self::Legacy(kind) => NotificationDto::email(kind),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Availability {
    pub email: bool,
    pub sms: bool,
    pub mobile_push: bool,
    pub web_push: bool,
}

impl Availability {
    pub fn has(self, channel: NotificationChannel) -> bool {
        match channel {
            NotificationChannel::Email => self.email,
            NotificationChannel::Sms => self.sms,
            NotificationChannel::MobilePush => self.mobile_push,
            NotificationChannel::WebPush => self.web_push,
        }
    }
}

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(tag = "channel", rename_all = "snake_case")]
pub enum PushSubscription {
    MobilePush {
        token: String,
    },
    WebPush {
        endpoint: String,
        p256dh: String,
        auth: String,
    },
}

impl PushSubscription {
    pub fn identity(&self) -> (NotificationChannel, &str) {
        match self {
            Self::MobilePush { token } => (NotificationChannel::MobilePush, token),
            Self::WebPush { endpoint, .. } => (NotificationChannel::WebPush, endpoint),
        }
    }
}
