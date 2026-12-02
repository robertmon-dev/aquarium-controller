use std::collections::VecDeque;

use anyhow::Context;

use crate::domain::{Monitor, Notice, Thresholds};
use crate::dto::Availability;
use crate::ports::{Destinations, JobQueue, Notifications, TelemetrySource};

pub struct SelectedNotifications<P, N> {
    pub preferences: P,
    pub available: Availability,
    pub queue: N,
}

impl<P: Destinations + Sync, N: JobQueue + Sync> Notifications for SelectedNotifications<P, N> {
    async fn publish(&self, notice: Notice) -> anyhow::Result<()> {
        let mut targets = self.preferences.targets(notice).await?;
        targets.retain(|job| self.available.has(job.channel));
        self.queue.enqueue(targets).await
    }
}

pub struct Observer {
    monitor: Monitor,
    limits: Thresholds,
    pending: VecDeque<Notice>,
}

impl Observer {
    pub fn new(limits: Thresholds) -> Self {
        Self {
            monitor: Monitor::default(),
            limits,
            pending: VecDeque::new(),
        }
    }

    pub async fn poll(
        &mut self,
        source: &impl TelemetrySource,
        notifications: &impl Notifications,
    ) -> anyhow::Result<()> {
        let reading = source.observe().await;
        let now = tokio::time::Instant::now().into_std();
        let (next, notice) = self
            .monitor
            .observe(reading.as_ref().ok().copied(), now, self.limits);
        self.monitor = next;
        self.pending.extend(notice);
        while let Some(&notice) = self.pending.front() {
            if let Err(error) = notifications.publish(notice).await {
                let error = error.context("publishing notification");
                return Err(match reading {
                    Ok(_) => error,
                    Err(cause) => error.context(format!("reading telemetry: {cause:#}")),
                });
            }
            self.pending.pop_front();
        }
        reading.map(drop).context("reading telemetry")
    }
}

#[cfg(test)]
mod tests;
