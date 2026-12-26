use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::domain::{Fault, Flood, Reading, Vitals};
use crate::ports::{DeviceFeed, SnapshotStore, TelemetrySource};

const PRUNE_EVERY: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy)]
pub struct Retention {
    pub every: Duration,
    pub keep: Duration,
}

type Flags = (Flood, bool, bool, Vec<Fault>);

#[derive(Default)]
struct Progress {
    saved: Option<(Instant, Flags)>,
    pruned: Option<Instant>,
}

pub struct RecordedDevice<F, S> {
    feed: F,
    store: S,
    retention: Retention,
    progress: Mutex<Progress>,
}

impl<F: DeviceFeed, S: SnapshotStore> RecordedDevice<F, S> {
    pub fn new(feed: F, store: S, retention: Retention) -> Self {
        Self {
            feed,
            store,
            retention,
            progress: Mutex::default(),
        }
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn save(&self, reading: &Reading, payload: &str, now: Instant) {
        let alarms = reading.vitals.as_ref().map(alarm_flags).unwrap_or_default();
        let due = self.progress().saved.as_ref().is_none_or(|(at, flags)| {
            *flags != alarms || now.duration_since(*at) >= self.retention.every
        });
        if !due {
            return;
        }
        match self.store.save(payload).await {
            Ok(()) => self.progress().saved = Some((now, alarms)),
            Err(error) => eprintln!("Iron Vox snapshot not saved: {error:#}"),
        }
    }

    async fn prune(&self, now: Instant) {
        let due = self
            .progress()
            .pruned
            .is_none_or(|at| now.duration_since(at) >= PRUNE_EVERY);
        if !due {
            return;
        }
        match self.store.prune(self.retention.keep).await {
            Ok(()) => self.progress().pruned = Some(now),
            Err(error) => eprintln!("Iron Vox old snapshots not removed: {error:#}"),
        }
    }
}

fn alarm_flags(vitals: &Vitals) -> Flags {
    (
        vitals.flood,
        vitals.ph_latched,
        vitals.debug,
        vitals.faults.clone(),
    )
}

impl<F: DeviceFeed, S: SnapshotStore> TelemetrySource for RecordedDevice<F, S> {
    async fn observe(&self) -> anyhow::Result<Reading> {
        let snapshot = self.feed.fetch().await?;
        let now = Instant::now();
        self.save(&snapshot.reading, &snapshot.payload, now).await;
        self.prune(now).await;
        Ok(snapshot.reading)
    }
}

#[cfg(test)]
mod tests;
