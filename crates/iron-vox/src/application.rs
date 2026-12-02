use std::collections::VecDeque;

use anyhow::Context;

use crate::domain::{AlarmLimits, Alarms, Alert, Monitor, Thresholds};
use crate::dto::Availability;
use crate::ports::{Destinations, JobQueue, Notifications, TelemetrySource};

pub struct SelectedNotifications<P, N> {
    pub preferences: P,
    pub available: Availability,
    pub queue: N,
}

impl<P: Destinations + Sync, N: JobQueue + Sync> Notifications for SelectedNotifications<P, N> {
    async fn publish(&self, alert: Alert) -> anyhow::Result<()> {
        let mut targets = self.preferences.targets(alert).await?;
        targets.retain(|job| self.available.has(job.channel));
        self.queue.enqueue(targets).await
    }
}

pub struct Observer {
    monitor: Monitor,
    limits: Thresholds,
    alarms: Alarms,
    alarm_limits: AlarmLimits,
    pending: VecDeque<Alert>,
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
        self.pending.extend(notice.map(Alert::from));
        match current.and_then(|reading| reading.vitals) {
            Some(vitals) => {
                let (next, alerts) = self.alarms.observe(vitals, now, self.alarm_limits);
                self.alarms = next;
                self.pending.extend(alerts);
            }
            None => self.alarms = self.alarms.interrupted(),
        }
        while let Some(&alert) = self.pending.front() {
            if let Err(error) = notifications.publish(alert).await {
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

pub mod recording;

#[cfg(test)]
mod tests;
