use std::future::Future;

use crate::domain::{Notice, NotificationSettings, Telemetry};

pub trait Preferences {
    fn load(&self) -> impl Future<Output = anyhow::Result<NotificationSettings>> + Send;
    fn set(&self, kind: Notice, enabled: bool) -> impl Future<Output = anyhow::Result<()>> + Send;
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
