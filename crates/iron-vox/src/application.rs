use anyhow::Context;

use crate::domain::Telemetry;
use crate::ports::{Notifications, TelemetrySource};

#[derive(Default)]
pub struct Observer {
    previous: Option<Telemetry>,
}

impl Observer {
    pub async fn poll(
        &mut self,
        source: &impl TelemetrySource,
        notifications: &impl Notifications,
    ) -> anyhow::Result<()> {
        let current = source.observe().await.context("reading telemetry")?;
        if let Some(notice) = current.notice(self.previous) {
            notifications
                .publish(notice)
                .await
                .context("publishing notification")?;
        }
        self.previous = Some(current);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
