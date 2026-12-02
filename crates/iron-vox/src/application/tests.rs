use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use anyhow::{ensure, Result};

use super::*;
use crate::domain::Notice;

struct Source(Option<Telemetry>);

impl TelemetrySource for Source {
    async fn observe(&self) -> Result<Telemetry> {
        self.0.context("query failed")
    }
}

#[derive(Default)]
struct Sink {
    fail_next: AtomicBool,
    delivered: Mutex<Vec<Notice>>,
}

impl Notifications for Sink {
    async fn publish(&self, notice: Notice) -> Result<()> {
        ensure!(
            !self.fail_next.swap(false, Ordering::Relaxed),
            "delivery failed"
        );
        self.delivered.lock().unwrap().push(notice);
        Ok(())
    }
}

#[tokio::test]
async fn announces_transitions_once_and_ignores_failed_queries() {
    let mut observer = Observer::default();
    let sink = Sink::default();
    let fresh = Source(Some(Telemetry::Fresh));
    let missing = Source(Some(Telemetry::Missing));

    observer.poll(&fresh, &sink).await.unwrap();
    assert!(observer.poll(&Source(None), &sink).await.is_err());
    observer.poll(&missing, &sink).await.unwrap();
    assert!(observer.poll(&Source(None), &sink).await.is_err());
    observer.poll(&missing, &sink).await.unwrap();
    observer.poll(&fresh, &sink).await.unwrap();
    observer.poll(&fresh, &sink).await.unwrap();

    assert_eq!(
        *sink.delivered.lock().unwrap(),
        [Notice::TelemetryMissing, Notice::TelemetryRestored]
    );
}

#[tokio::test]
async fn retries_an_initial_alert_after_publication_fails() {
    let mut observer = Observer::default();
    let sink = Sink::default();
    let missing = Source(Some(Telemetry::Missing));
    sink.fail_next.store(true, Ordering::Relaxed);
    assert!(observer.poll(&missing, &sink).await.is_err());
    observer.poll(&missing, &sink).await.unwrap();
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TelemetryMissing]);
}
