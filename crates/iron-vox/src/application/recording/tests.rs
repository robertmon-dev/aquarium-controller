use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{ensure, Result};

use super::*;
use crate::domain::Telemetry;
use crate::ports::Snapshot;

#[derive(Clone, Default)]
struct Feed {
    leak: Arc<AtomicBool>,
    debug: Arc<AtomicBool>,
}

impl DeviceFeed for Feed {
    async fn fetch(&self) -> Result<Snapshot> {
        let leak = self.leak.load(Ordering::Relaxed);
        Ok(Snapshot {
            reading: Reading {
                telemetry: Telemetry::Fresh { uptime_s: 1 },
                vitals: Some(Vitals {
                    flood: Flood {
                        under_sump: leak,
                        ..Flood::default()
                    },
                    tank_c: None,
                    sump_c: None,
                    ph_latched: false,
                    faults: Vec::new(),
                    debug: self.debug.load(Ordering::Relaxed),
                }),
                boot: None,
            },
            payload: format!("leak={leak}"),
        })
    }
}

#[derive(Clone, Default)]
struct Store {
    broken: Arc<AtomicBool>,
    saved: Arc<Mutex<Vec<String>>>,
    pruned: Arc<Mutex<Vec<Duration>>>,
}

impl SnapshotStore for Store {
    async fn save(&self, payload: &str) -> Result<()> {
        ensure!(!self.broken.load(Ordering::Relaxed), "database down");
        self.saved.lock().unwrap().push(payload.to_owned());
        Ok(())
    }

    async fn prune(&self, older_than: Duration) -> Result<()> {
        self.pruned.lock().unwrap().push(older_than);
        Ok(())
    }
}

const KEEP: Duration = Duration::from_secs(30 * 86_400);

fn recorded(feed: Feed, store: Store) -> RecordedDevice<Feed, Store> {
    RecordedDevice::new(
        feed,
        store,
        Retention {
            every: Duration::from_secs(60),
            keep: KEEP,
        },
    )
}

async fn after(seconds: u64, device: &RecordedDevice<Feed, Store>) {
    tokio::time::advance(Duration::from_secs(seconds)).await;
    device.observe().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn saves_on_the_interval_and_at_once_when_an_alarm_changes() {
    let (feed, store) = (Feed::default(), Store::default());
    let device = recorded(feed.clone(), store.clone());
    for seconds in [0, 10, 40] {
        after(seconds, &device).await;
    }
    feed.leak.store(true, Ordering::Relaxed);
    after(1, &device).await;
    after(10, &device).await;
    after(60, &device).await;
    assert_eq!(
        *store.saved.lock().unwrap(),
        ["leak=false", "leak=true", "leak=true"]
    );
}

#[tokio::test(start_paused = true)]
async fn entering_debug_saves_at_once() {
    let (feed, store) = (Feed::default(), Store::default());
    let device = recorded(feed.clone(), store.clone());
    after(0, &device).await;
    feed.debug.store(true, Ordering::Relaxed);
    after(10, &device).await;
    assert_eq!(store.saved.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_failing_database_does_not_hide_the_reading_and_the_save_is_retried() {
    let store = Store::default();
    store.broken.store(true, Ordering::Relaxed);
    let device = recorded(Feed::default(), store.clone());
    after(0, &device).await;
    store.broken.store(false, Ordering::Relaxed);
    after(10, &device).await;
    assert_eq!(store.saved.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn removes_old_snapshots_once_an_hour() {
    let store = Store::default();
    let device = recorded(Feed::default(), store.clone());
    for seconds in [0, 1800, 1799, 1] {
        after(seconds, &device).await;
    }
    assert_eq!(*store.pruned.lock().unwrap(), [KEEP, KEEP]);
}
