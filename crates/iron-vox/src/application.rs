use anyhow::Context;

use crate::domain::{Notice, Telemetry};
use crate::ports::{Notifications, Preferences, TelemetrySource};

pub struct SelectedNotifications<P, N> {
    pub preferences: P,
    pub queue: N,
}

impl<P: Preferences + Sync, N: Notifications + Sync> Notifications for SelectedNotifications<P, N> {
    async fn publish(&self, notice: Notice) -> anyhow::Result<()> {
        if self.preferences.load().await?.enabled(notice) {
            self.queue.publish(notice).await?;
        }
        Ok(())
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
