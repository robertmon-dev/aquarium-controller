use std::future::Future;

use crate::domain::{Notice, Telemetry};

use crate::dto::{NotificationChannel, NotificationDto, NotificationPreferenceDto};

pub trait Preferences {
    fn load(&self) -> impl Future<Output = anyhow::Result<Vec<NotificationPreferenceDto>>> + Send;
    fn set(
        &self,
        kind: Notice,
        channel: NotificationChannel,
        enabled: bool,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
}

pub trait Destinations {
    fn targets(
        &self,
        kind: Notice,
    ) -> impl Future<Output = anyhow::Result<Vec<NotificationDto>>> + Send;
}

pub trait JobQueue {
    fn enqueue(
        &self,
        jobs: Vec<NotificationDto>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
}

#[derive(Debug)]
pub enum DeliveryError {
    Permanent(anyhow::Error),
    Transient(anyhow::Error),
}

impl From<anyhow::Error> for DeliveryError {
    fn from(error: anyhow::Error) -> Self {
        Self::Transient(error)
    }
}

pub trait Delivery {
    fn deliver(
        &self,
        job: NotificationDto,
    ) -> impl Future<Output = Result<(), DeliveryError>> + Send;
}

pub trait TelemetrySource {
    async fn observe(&self) -> anyhow::Result<Telemetry>;
}

pub trait Notifications {
    fn publish(
        &self,
        notice: Notice,
    ) -> impl std::future::Future<Output = anyhow::Result<()>> + Send;
}
