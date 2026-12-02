use anyhow::Context;

use crate::domain::{Notice, Telemetry};
use crate::ports::{Destinations, JobQueue, Notifications, TelemetrySource};

pub struct SelectedNotifications<P, N> {
    pub preferences: P,
    pub queue: N,
}

impl<P: Destinations + Sync, N: JobQueue + Sync> Notifications for SelectedNotifications<P, N> {
    async fn publish(&self, notice: Notice) -> anyhow::Result<()> {
        let targets = self.preferences.targets(notice).await?;
        self.queue.enqueue(targets).await
    }
}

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
