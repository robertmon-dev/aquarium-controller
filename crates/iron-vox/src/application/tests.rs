use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use anyhow::{ensure, Result};

use super::*;
use crate::domain::{AlarmLimits, Alert, Notice, Reading, Telemetry, Thresholds, Vitals};
use crate::dto::{Availability, NotificationChannel, NotificationDto};

struct Source(Option<Telemetry>);

impl TelemetrySource for Source {
    async fn observe(&self) -> Result<Reading> {
        self.0.map(Reading::from).context("query failed")
    }
}

struct Wet;

impl TelemetrySource for Wet {
    async fn observe(&self) -> Result<Reading> {
        Ok(Reading {
            telemetry: Telemetry::Fresh { uptime_s: 1 },
            vitals: Some(Vitals {
                leak: true,
                tank_c: Some(26.0),
                sump_c: None,
                ph_latched: false,
            }),
        })
    }
}

#[derive(Default)]
struct Sink {
    fail_next: AtomicBool,
    fail_next_record: AtomicBool,
    recorded: Mutex<Vec<Notice>>,
    raised: Mutex<Vec<SystemTime>>,
    delivered: Mutex<Vec<Notice>>,
}

impl Notifications for Sink {
    async fn record(&self, alert: Alert, raised: SystemTime) -> Result<()> {
        ensure!(
            !self.fail_next_record.swap(false, Ordering::Relaxed),
            "history failed"
        );
        self.recorded.lock().unwrap().push(alert.notice);
        self.raised.lock().unwrap().push(raised);
        Ok(())
    }

    async fn publish(&self, alert: Alert, _raised: SystemTime) -> Result<()> {
        ensure!(
            !self.fail_next.swap(false, Ordering::Relaxed),
            "delivery failed"
        );
        self.delivered.lock().unwrap().push(alert.notice);
        Ok(())
    }
}

struct Station {
    observer: Observer,
    courier: Courier,
}

impl Station {
    async fn poll(&mut self, source: &impl TelemetrySource, sink: &Sink) -> Result<()> {
        let observed = self.observer.poll(source, sink).await;
        observed.and(self.courier.flush(sink).await)
    }
}

fn observer() -> Station {
    observer_recovering_after(Duration::ZERO)
}

fn observer_recovering_after(recovery_after: Duration) -> Station {
    let thresholds = Thresholds {
        outage_after: Duration::from_secs(300),
        recovery_after,
        stall_after: Duration::from_secs(60),
    };
    let alarms = AlarmLimits {
        min_c: 24.0,
        max_c: 29.0,
        alert_after: Duration::from_secs(60),
        recovery_after,
        stall_after: Duration::from_secs(60),
    };
    let (observer, courier) = Observer::new(thresholds, alarms);
    Station { observer, courier }
}

#[tokio::test]
async fn a_leak_that_could_not_be_published_is_sent_on_the_next_poll() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.fail_next.store(true, Ordering::Relaxed);
    assert!(observer.poll(&Wet, &sink).await.is_err());
    observer.poll(&Wet, &sink).await.unwrap();
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::LeakDetected]);
}

#[tokio::test]
async fn announces_transitions_once_and_ignores_failed_queries() {
    let mut observer = observer();
    let sink = Sink::default();
    let fresh = Source(Some(Telemetry::Fresh { uptime_s: 1 }));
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
    let mut observer = observer();
    let sink = Sink::default();
    let missing = Source(Some(Telemetry::Missing));
    sink.fail_next.store(true, Ordering::Relaxed);
    assert!(observer.poll(&missing, &sink).await.is_err());
    observer.poll(&missing, &sink).await.unwrap();
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TelemetryMissing]);
}

#[tokio::test]
async fn delivers_a_failed_alert_before_the_recovery_that_followed_it() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.fail_next.store(true, Ordering::Relaxed);
    let missing = Source(Some(Telemetry::Missing));
    assert!(observer.poll(&missing, &sink).await.is_err());
    let fresh = Source(Some(Telemetry::Fresh { uptime_s: 1 }));
    observer.poll(&fresh, &sink).await.unwrap();
    assert_eq!(
        *sink.delivered.lock().unwrap(),
        [Notice::TelemetryMissing, Notice::TelemetryRestored]
    );
}

#[tokio::test(start_paused = true)]
async fn retries_a_failed_recovery_even_after_the_streak_would_have_stalled() {
    let mut observer = observer_recovering_after(Duration::from_secs(120));
    let sink = Sink::default();
    let missing = Source(Some(Telemetry::Missing));
    observer.poll(&missing, &sink).await.unwrap();
    for uptime_s in [30, 60, 90, 120] {
        tokio::time::advance(Duration::from_secs(30)).await;
        let fresh = Source(Some(Telemetry::Fresh { uptime_s }));
        observer.poll(&fresh, &sink).await.unwrap();
    }
    sink.fail_next.store(true, Ordering::Relaxed);
    tokio::time::advance(Duration::from_secs(30)).await;
    let fresh = Source(Some(Telemetry::Fresh { uptime_s: 150 }));
    assert!(observer.poll(&fresh, &sink).await.is_err());
    tokio::time::advance(Duration::from_secs(90)).await;
    let fresh = Source(Some(Telemetry::Fresh { uptime_s: 240 }));
    observer.poll(&fresh, &sink).await.unwrap();
    assert_eq!(
        *sink.delivered.lock().unwrap(),
        [Notice::TelemetryMissing, Notice::TelemetryRestored]
    );
}

#[tokio::test(start_paused = true)]
async fn alerts_once_queries_have_failed_for_the_whole_outage_period() {
    let mut observer = observer();
    let sink = Sink::default();
    let failing = Source(None);
    assert!(observer.poll(&failing, &sink).await.is_err());
    tokio::time::advance(Duration::from_secs(299)).await;
    assert!(observer.poll(&failing, &sink).await.is_err());
    assert!(sink.delivered.lock().unwrap().is_empty());
    tokio::time::advance(Duration::from_secs(1)).await;
    assert!(observer.poll(&failing, &sink).await.is_err());
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TelemetryMissing]);
}

#[tokio::test(start_paused = true)]
async fn flushes_a_pending_notice_during_a_poll_whose_query_fails() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.fail_next.store(true, Ordering::Relaxed);
    let missing = Source(Some(Telemetry::Missing));
    assert!(observer.poll(&missing, &sink).await.is_err());
    assert!(sink.delivered.lock().unwrap().is_empty());
    tokio::time::advance(Duration::from_secs(30)).await;
    assert!(observer.poll(&Source(None), &sink).await.is_err());
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TelemetryMissing]);
}

#[tokio::test]
async fn reports_a_failed_query_together_with_a_failed_history_write() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.fail_next_record.store(true, Ordering::Relaxed);
    let missing = Source(Some(Telemetry::Missing));
    assert!(observer.poll(&missing, &sink).await.is_err());
    sink.fail_next_record.store(true, Ordering::Relaxed);
    let error = observer.poll(&Source(None), &sink).await.unwrap_err();
    let report = format!("{error:#}");
    assert!(report.contains("query failed"), "{report}");
    assert!(report.contains("history failed"), "{report}");
    observer.poll(&missing, &sink).await.unwrap();
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TelemetryMissing]);
}

#[tokio::test]
async fn records_an_alert_once_however_often_publishing_is_retried() {
    let mut observer = observer();
    let sink = Sink::default();
    let missing = Source(Some(Telemetry::Missing));
    sink.fail_next_record.store(true, Ordering::Relaxed);
    assert!(observer.poll(&missing, &sink).await.is_err());
    assert!(sink.delivered.lock().unwrap().is_empty());
    sink.fail_next.store(true, Ordering::Relaxed);
    assert!(observer.poll(&missing, &sink).await.is_err());
    observer.poll(&missing, &sink).await.unwrap();
    assert_eq!(*sink.recorded.lock().unwrap(), [Notice::TelemetryMissing]);
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TelemetryMissing]);
}

struct Everyone;

impl History for Everyone {
    async fn record(&self, _alert: Alert, _raised: SystemTime) -> Result<()> {
        Ok(())
    }
}

impl Destinations for Everyone {
    async fn targets(&self, alert: Alert) -> Result<Vec<NotificationDto>> {
        Ok([
            NotificationChannel::Email,
            NotificationChannel::Sms,
            NotificationChannel::MobilePush,
            NotificationChannel::WebPush,
        ]
        .map(|channel| NotificationDto::new(alert, channel, None))
        .to_vec())
    }
}

#[derive(Default)]
struct Queued(Mutex<Vec<NotificationChannel>>);

impl JobQueue for Queued {
    async fn enqueue(&self, jobs: Vec<NotificationDto>) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .extend(jobs.into_iter().map(|job| job.channel));
        Ok(())
    }
}

#[tokio::test]
async fn queues_only_channels_that_have_a_worker() {
    let notifications = SelectedNotifications {
        preferences: Everyone,
        available: Availability {
            sms: true,
            ..Availability::default()
        },
        queue: Queued::default(),
    };
    notifications
        .publish(Notice::TelemetryMissing.into(), SystemTime::now())
        .await
        .unwrap();
    assert_eq!(
        *notifications.queue.0.lock().unwrap(),
        [NotificationChannel::Sms]
    );
}

mod faults;
