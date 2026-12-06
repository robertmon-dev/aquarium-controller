use std::future::Future;
use std::time::{Duration, SystemTime};

use crate::domain::{Alert, Occurrence, OpenIncident, Reading, Topic};

use crate::dto::inbox::{IncidentDto, IncidentsDto, NotificationStatus};
use crate::dto::{NotificationChannel, NotificationDto, NotificationPreferenceDto};

pub trait Readiness {
    fn ready(&self) -> impl Future<Output = anyhow::Result<()>> + Send;
}

pub trait Preferences {
    fn load(&self) -> impl Future<Output = anyhow::Result<Vec<NotificationPreferenceDto>>> + Send;
    fn set(
        &self,
        kind: Topic,
        channel: NotificationChannel,
        enabled: bool,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
}

pub trait Destinations {
    fn targets(
        &self,
        alert: Alert,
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
    async fn observe(&self) -> anyhow::Result<Reading>;
}

#[derive(Clone, Copy)]
pub struct Waiting {
    pub id: i64,
    pub alert: Alert,
    pub raised: SystemTime,
}

pub trait History {
    fn record(
        &self,
        occurrence: Occurrence,
        at: SystemTime,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
    fn open_incidents(&self) -> impl Future<Output = anyhow::Result<Vec<OpenIncident>>> + Send;
    fn waiting(&self) -> impl Future<Output = anyhow::Result<Option<Waiting>>> + Send;
    fn queued(&self, id: i64) -> impl Future<Output = anyhow::Result<()>> + Send;
}

pub trait Inbox {
    fn list(&self, limit: i64) -> impl Future<Output = anyhow::Result<IncidentsDto>> + Send;
    fn mark(
        &self,
        id: i64,
        status: NotificationStatus,
    ) -> impl Future<Output = anyhow::Result<Option<IncidentDto>>> + Send;
    fn read_all(&self) -> impl Future<Output = anyhow::Result<u64>> + Send;
}

pub trait Notifications {
    fn record(
        &self,
        occurrence: Occurrence,
        at: SystemTime,
    ) -> impl Future<Output = anyhow::Result<()>> + Send;
    fn open_incidents(&self) -> impl Future<Output = anyhow::Result<Vec<OpenIncident>>> + Send;
    fn waiting(&self) -> impl Future<Output = anyhow::Result<Option<Waiting>>> + Send;
    fn publish(&self, next: Waiting) -> impl Future<Output = anyhow::Result<()>> + Send;
}

pub struct Snapshot {
    pub reading: Reading,
    pub payload: String,
}

pub trait DeviceFeed {
    async fn fetch(&self) -> anyhow::Result<Snapshot>;
}

pub trait SnapshotStore {
    async fn save(&self, payload: &str) -> anyhow::Result<()>;
    async fn prune(&self, older_than: Duration) -> anyhow::Result<()>;
}
