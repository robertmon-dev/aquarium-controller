use crate::domain::{Notice, Telemetry};

pub trait TelemetrySource {
    async fn observe(&self) -> anyhow::Result<Telemetry>;
}

pub trait Notifications {
    fn publish(
        &self,
        notice: Notice,
    ) -> impl std::future::Future<Output = anyhow::Result<()>> + Send;
}
