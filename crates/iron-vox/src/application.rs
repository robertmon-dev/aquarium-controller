use std::collections::VecDeque;
use std::time::SystemTime;

use anyhow::Context;
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::domain::{AlarmLimits, Alarms, Alert, Monitor, Reading, Telemetry, Thresholds};
use crate::dto::Availability;
use crate::ports::{Destinations, History, JobQueue, Notifications, TelemetrySource};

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

    async fn publish(&self, alert: Alert, raised: SystemTime) -> anyhow::Result<()> {
        let mut targets = self.preferences.targets(alert).await?;
        targets.retain(|job| self.available.has(job.channel));
        let targets = targets.into_iter().map(|job| job.raised(raised)).collect();
        self.queue.enqueue(targets).await
    }
}

pub struct Observer {
    monitor: Monitor,
    limits: Thresholds,
    alarms: Alarms,
    alarm_limits: AlarmLimits,
    unrecorded: VecDeque<Raised>,
    recorded: UnboundedSender<Raised>,
}

impl Observer {
    pub fn new(limits: Thresholds, alarm_limits: AlarmLimits) -> (Self, Courier) {
        let (recorded, inbox) = mpsc::unbounded_channel();
        let observer = Self {
            monitor: Monitor::default(),
            limits,
            alarms: Alarms::default(),
            alarm_limits,
            unrecorded: VecDeque::new(),
            recorded,
        };
        (observer, Courier::new(inbox))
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
            let _ = self.recorded.send(next);
            self.unrecorded.pop_front();
        }
        Ok(())
    }
}

mod courier;
pub use courier::Courier;
use courier::Raised;

pub mod recording;

#[cfg(test)]
mod tests;
