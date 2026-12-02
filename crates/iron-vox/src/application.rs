use std::collections::VecDeque;
use std::time::SystemTime;

use anyhow::Context;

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

    async fn publish(&self, alert: Alert) -> anyhow::Result<()> {
        let mut targets = self.preferences.targets(alert).await?;
        targets.retain(|job| self.available.has(job.channel));
        self.queue.enqueue(targets).await
    }
}

#[derive(Clone, Copy)]
struct Pending {
    alert: Alert,
    raised: SystemTime,
    recorded: bool,
}

impl From<Alert> for Pending {
    fn from(alert: Alert) -> Self {
        Self {
            alert,
            raised: SystemTime::now(),
            recorded: false,
        }
    }
}

pub struct Observer {
    monitor: Monitor,
    limits: Thresholds,
    alarms: Alarms,
    alarm_limits: AlarmLimits,
    pending: VecDeque<Pending>,
}

impl Observer {
    pub fn new(limits: Thresholds, alarm_limits: AlarmLimits) -> Self {
        Self {
            monitor: Monitor::default(),
            limits,
            alarms: Alarms::default(),
            alarm_limits,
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
        let current = reading.as_ref().ok().copied();
        let telemetry = current.map(|reading| reading.telemetry);
        let (next, notice) = self.monitor.observe(telemetry, now, self.limits);
        self.monitor = next;
        self.pending
            .extend(notice.map(|notice| Pending::from(Alert::from(notice))));
        if let Some(Reading {
            telemetry: Telemetry::Fresh { uptime_s },
            vitals: Some(vitals),
        }) = current
        {
            let (next, alerts) = self
                .alarms
                .observe(uptime_s, vitals, now, self.alarm_limits);
            self.alarms = next;
            self.pending.extend(alerts.into_iter().map(Pending::from));
        }
        if let Err(error) = self.flush(notifications).await {
            return Err(match reading {
                Ok(_) => error,
                Err(cause) => error.context(format!("reading telemetry: {cause:#}")),
            });
        }
        reading.map(drop).context("reading telemetry")
    }

    async fn flush(&mut self, notifications: &impl Notifications) -> anyhow::Result<()> {
        let recorded = self.record_pending(notifications).await;
        while let Some(next) = self.pending.front().filter(|next| next.recorded) {
            notifications
                .publish(next.alert)
                .await
                .context("publishing notification")?;
            self.pending.pop_front();
        }
        recorded
    }

    async fn record_pending(&mut self, notifications: &impl Notifications) -> anyhow::Result<()> {
        for next in self.pending.iter_mut().filter(|next| !next.recorded) {
            notifications
                .record(next.alert, next.raised)
                .await
                .context("recording notification")?;
            next.recorded = true;
        }
        Ok(())
    }
}

pub mod recording;

#[cfg(test)]
mod tests;
