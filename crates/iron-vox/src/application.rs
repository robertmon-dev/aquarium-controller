use std::collections::VecDeque;
use std::time::SystemTime;

use anyhow::Context;
use tokio::sync::watch;

use crate::domain::{
    AlarmLimits, Alarms, IncidentKind, LastReading, Monitor, Notice, Occurrence, OpenIncident,
    Reading, Telemetry, Thresholds, Vitals,
};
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
    async fn record(&self, occurrence: Occurrence, at: SystemTime) -> anyhow::Result<()> {
        self.preferences.record(occurrence, at).await
    }

    async fn open_incidents(&self) -> anyhow::Result<Vec<OpenIncident>> {
        self.preferences.open_incidents().await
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
    resumed: bool,
    last_fresh: Option<(u64, LastReading)>,
    last_boot: Option<u32>,
    unrecorded: VecDeque<Pending>,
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
            resumed: false,
            last_fresh: None,
            last_boot: None,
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
        if !self.resumed {
            let open = notifications
                .open_incidents()
                .await
                .context("reading open incidents")?;
            self.resume(&open);
        }
        let reading = source.observe().await;
        let now = tokio::time::Instant::now().into_std();
        let telemetry = reading.as_ref().ok().map(|reading| reading.telemetry);
        let (next, notice) = self.monitor.observe(telemetry, now, self.limits);
        self.monitor = next;
        if let Some(notice) = notice {
            let last = self
                .last_fresh
                .filter(|_| notice == Notice::TelemetryMissing)
                .map(|(_, last)| last);
            self.unrecorded.push_back(Pending::now(Occurrence::Raised {
                alert: notice.into(),
                last,
            }));
        }
        if let Ok(Reading {
            telemetry: Telemetry::Fresh { uptime_s },
            vitals,
            ..
        }) = &reading
        {
            self.remember(*uptime_s, vitals.as_ref());
            if let Some(vitals) = vitals {
                let alarms = std::mem::take(&mut self.alarms);
                let (next, occurrences) = alarms.observe(*uptime_s, vitals, now, self.alarm_limits);
                self.alarms = next;
                self.unrecorded
                    .extend(occurrences.into_iter().map(Pending::now));
            }
        }
        if let Ok(Reading {
            boot: Some(boot), ..
        }) = &reading
        {
            if self.last_boot != Some(boot.id) {
                self.last_boot = Some(boot.id);
                self.unrecorded
                    .push_back(Pending::now(Occurrence::Booted(*boot)));
            }
        }
        if let Err(error) = self.record(notifications).await {
            return Err(match reading {
                Ok(_) => error,
                Err(cause) => error.context(format!("reading telemetry: {cause:#}")),
            });
        }
        reading.map(drop).context("reading telemetry")
    }

    fn resume(&mut self, open: &[OpenIncident]) {
        let now = tokio::time::Instant::now().into_std();
        if open
            .iter()
            .any(|incident| incident.key.kind == IncidentKind::TelemetryMissing)
        {
            self.monitor.resume();
        }
        self.alarms.resume(open, now, self.alarm_limits);
        self.resumed = true;
    }

    fn remember(&mut self, uptime_s: u64, vitals: Option<&Vitals>) {
        if self.last_fresh.is_some_and(|(seen, _)| seen == uptime_s) {
            return;
        }
        let last = LastReading {
            at: SystemTime::now(),
            celsius: vitals.and_then(|vitals| vitals.tank_c),
        };
        self.last_fresh = Some((uptime_s, last));
    }

    async fn record(&mut self, notifications: &impl Notifications) -> anyhow::Result<()> {
        while let Some(&next) = self.unrecorded.front() {
            notifications
                .record(next.occurrence, next.at)
                .await
                .context("recording notification")?;
            if next.occurrence.raised().is_some() {
                self.recorded.send_replace(());
            }
            self.unrecorded.pop_front();
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Pending {
    occurrence: Occurrence,
    at: SystemTime,
}

impl Pending {
    fn now(occurrence: Occurrence) -> Self {
        Self {
            occurrence,
            at: SystemTime::now(),
        }
    }
}

mod courier;
pub use courier::Courier;

pub mod recording;

#[cfg(test)]
mod tests;
