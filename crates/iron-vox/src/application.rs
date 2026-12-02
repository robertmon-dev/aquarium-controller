use std::collections::VecDeque;
use std::time::SystemTime;

use anyhow::Context;
use tokio::sync::watch;

use crate::domain::{AlarmLimits, Alarms, Alert, Monitor, Reading, Telemetry, Thresholds};
use crate::dto::Availability;
use crate::ports::{Destinations, History, JobQueue, Notifications, TelemetrySource, Waiting};

pub struct SelectedNotifications<P, N> {
    pub preferences: P,
    pub available: Availability,
    pub queue: N,
}

impl<P: Destinations + History + Sync, N: JobQueue + Sync> Notifications
    for SelectedNotifications<P, N>
{
    async fn record(&self, alert: Alert, raised: SystemTime) -> anyhow::Result<()> {
        self.preferences.record(alert, raised).await
    }

    async fn waiting(&self) -> anyhow::Result<Option<Waiting>> {
        self.preferences.waiting().await
    }

    async fn publish(&self, next: Waiting) -> anyhow::Result<()> {
        let mut targets = self.preferences.targets(next.alert).await?;
        targets.retain(|job| self.available.has(job.channel));
        let targets = targets
            .into_iter()
            .map(|job| job.raised(next.raised))
            .collect();
        self.queue.enqueue(targets).await?;
        self.preferences.queued(next.id).await
    }
}

pub struct Observer {
    monitor: Monitor,
    limits: Thresholds,
    alarms: Alarms,
    alarm_limits: AlarmLimits,
    unrecorded: VecDeque<Raised>,
    recorded: watch::Sender<()>,
}

impl Observer {
    pub fn new(limits: Thresholds, alarm_limits: AlarmLimits) -> (Self, Courier) {
        let (recorded, news) = watch::channel(());
        let observer = Self {
            monitor: Monitor::default(),
            limits,
            alarms: Alarms::default(),
            alarm_limits,
            unrecorded: VecDeque::new(),
            recorded,
        };
        (observer, Courier::new(news))
    }

    pub async fn poll(
        &mut self,
        source: &impl TelemetrySource,
        notifications: &impl Notifications,
    ) -> anyhow::Result<()> {
        let reading = source.observe().await;
        let now = tokio::time::Instant::now().into_std();
        let current = reading.as_ref().ok().copied();
        let telemetry = current.map(|reading| reading.telemetry);
        let (next, notice) = self.monitor.observe(telemetry, now, self.limits);
        self.monitor = next;
        self.unrecorded
            .extend(notice.map(|notice| Raised::from(Alert::from(notice))));
        if let Some(Reading {
            telemetry: Telemetry::Fresh { uptime_s },
            vitals: Some(vitals),
        }) = current
        {
            let (next, alerts) = self
                .alarms
                .observe(uptime_s, vitals, now, self.alarm_limits);
            self.alarms = next;
            self.unrecorded.extend(alerts.into_iter().map(Raised::from));
        }
        if let Err(error) = self.record(notifications).await {
            return Err(match reading {
                Ok(_) => error,
                Err(cause) => error.context(format!("reading telemetry: {cause:#}")),
            });
        }
        reading.map(drop).context("reading telemetry")
    }

    async fn record(&mut self, notifications: &impl Notifications) -> anyhow::Result<()> {
        while let Some(&next) = self.unrecorded.front() {
            notifications
                .record(next.alert, next.at)
                .await
                .context("recording notification")?;
            self.recorded.send_replace(());
            self.unrecorded.pop_front();
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Raised {
    alert: Alert,
    at: SystemTime,
}

impl From<Alert> for Raised {
    fn from(alert: Alert) -> Self {
        Self {
            alert,
            at: SystemTime::now(),
        }
    }
}

mod courier;
pub use courier::Courier;

pub mod recording;

#[cfg(test)]
mod tests;
