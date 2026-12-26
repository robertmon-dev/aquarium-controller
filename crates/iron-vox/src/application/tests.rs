use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use anyhow::{ensure, Result};

use super::*;
use crate::domain::{
    AlarmLimits, Alert, Boot, Flood, IncidentKey, IncidentKind, Notice, Occurrence, OpenIncident,
    Reading, Subject, Telemetry, Thresholds, Vitals,
};
use crate::dto::{Availability, NotificationChannel, NotificationDto};
use crate::ports::Waiting;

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
                flood: Flood {
                    under_reservoir: true,
                    ..Flood::default()
                },
                tank_c: Some(26.0),
                sump_c: None,
                ph_latched: false,
                faults: Vec::new(),
                debug: false,
            }),
            boot: None,
        })
    }
}

struct Booting(Mutex<VecDeque<u32>>);

impl TelemetrySource for Booting {
    async fn observe(&self) -> Result<Reading> {
        let mut ids = self.0.lock().unwrap();
        let id = *ids.front().unwrap();
        if ids.len() > 1 {
            ids.pop_front();
        }
        Ok(Reading {
            telemetry: Telemetry::Fresh {
                uptime_s: u64::from(id),
            },
            vitals: None,
            boot: Some(Boot {
                id,
                unexpected: true,
                cause: Subject::new("panic"),
                debug: false,
            }),
        })
    }
}

#[derive(Default)]
struct Sink {
    fail_next: AtomicBool,
    fail_next_record: AtomicBool,
    fail_open: AtomicBool,
    occurrences: Mutex<Vec<Occurrence>>,
    open: Mutex<Vec<OpenIncident>>,
    recorded: Mutex<Vec<Notice>>,
    raised: Mutex<Vec<SystemTime>>,
    unsent: Mutex<VecDeque<Waiting>>,
    delivered: Mutex<Vec<Notice>>,
}

impl Notifications for Sink {
    async fn record(&self, occurrence: Occurrence, raised: SystemTime) -> Result<()> {
        ensure!(
            !self.fail_next_record.swap(false, Ordering::Relaxed),
            "history failed"
        );
        self.occurrences.lock().unwrap().push(occurrence);
        let Some(alert) = occurrence.raised() else {
            return Ok(());
        };
        self.recorded.lock().unwrap().push(alert.notice);
        self.raised.lock().unwrap().push(raised);
        let id = self.recorded.lock().unwrap().len() as i64;
        self.unsent
            .lock()
            .unwrap()
            .push_back(Waiting { id, alert, raised });
        Ok(())
    }

    async fn open_incidents(&self) -> Result<Vec<OpenIncident>> {
        ensure!(
            !self.fail_open.swap(false, Ordering::Relaxed),
            "incidents unreadable"
        );
        Ok(self.open.lock().unwrap().clone())
    }

    async fn waiting(&self) -> Result<Option<Waiting>> {
        Ok(self.unsent.lock().unwrap().front().copied())
    }

    async fn publish(&self, next: Waiting) -> Result<()> {
        ensure!(
            !self.fail_next.swap(false, Ordering::Relaxed),
            "delivery failed"
        );
        self.delivered.lock().unwrap().push(next.alert.notice);
        self.unsent
            .lock()
            .unwrap()
            .retain(|kept| kept.id != next.id);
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
        remind_every: None,
    };
    let (observer, courier) = Observer::new(thresholds, alarms);
    Station { observer, courier }
}

#[tokio::test]
async fn each_boot_is_recorded_once_per_process() {
    let source = Booting(Mutex::new(VecDeque::from([5, 5, 6, 6])));
    let sink = Sink::default();
    let mut station = observer();
    for _ in 0..4 {
        station.poll(&source, &sink).await.unwrap();
    }
    let booted: Vec<u32> = sink
        .occurrences
        .lock()
        .unwrap()
        .iter()
        .filter_map(|occurrence| match occurrence {
            Occurrence::Booted(boot) => Some(boot.id),
            _ => None,
        })
        .collect();
    assert_eq!(booted, [5, 6]);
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

#[tokio::test]
async fn a_lost_feed_carries_the_last_fresh_reading() {
    let mut observer = observer();
    let sink = Sink::default();
    observer.poll(&Wet, &sink).await.unwrap();
    observer
        .poll(&Source(Some(Telemetry::Missing)), &sink)
        .await
        .unwrap();
    let lost = sink
        .occurrences
        .lock()
        .unwrap()
        .iter()
        .find_map(|occurrence| match occurrence {
            Occurrence::Raised { alert, last } if alert.notice == Notice::TelemetryMissing => {
                Some(*last)
            }
            _ => None,
        })
        .flatten()
        .expect("no last reading");
    assert_eq!(lost.celsius, Some(26.0));
    let first = sink.occurrences.lock().unwrap()[0];
    assert!(matches!(
        first,
        Occurrence::Raised { alert, last: None } if alert.notice == Notice::LeakDetected
    ));
}

#[tokio::test]
async fn open_incidents_are_resumed_before_the_first_reading() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.open.lock().unwrap().push(OpenIncident {
        key: IncidentKey {
            kind: IncidentKind::Leak,
            subject: Subject::new("under_reservoir"),
        },
        elapsed: Duration::from_secs(60),
        peak: None,
    });
    observer.poll(&Wet, &sink).await.unwrap();
    assert!(sink.recorded.lock().unwrap().is_empty());
    assert!(sink.occurrences.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_resumed_outage_is_not_announced_again() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.open.lock().unwrap().push(OpenIncident {
        key: IncidentKey::plain(IncidentKind::TelemetryMissing),
        elapsed: Duration::from_secs(60),
        peak: None,
    });
    let missing = Source(Some(Telemetry::Missing));
    observer.poll(&missing, &sink).await.unwrap();
    observer.poll(&missing, &sink).await.unwrap();
    assert!(sink.occurrences.lock().unwrap().is_empty());
}

#[tokio::test]
async fn occurrences_are_recorded_in_the_order_they_were_queued() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.open.lock().unwrap().push(OpenIncident {
        key: IncidentKey::plain(IncidentKind::PhLatched),
        elapsed: Duration::from_secs(60),
        peak: None,
    });
    observer.poll(&Wet, &sink).await.unwrap();
    let occurrences = sink.occurrences.lock().unwrap();
    assert!(matches!(
        occurrences[..],
        [
            Occurrence::Raised { alert, .. },
            Occurrence::Ended(IncidentKey {
                kind: IncidentKind::PhLatched,
                subject: None
            }),
        ] if alert.notice == Notice::LeakDetected
    ));
}

#[tokio::test]
async fn an_unreadable_resume_is_retried_on_the_next_poll() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.fail_open.store(true, Ordering::Relaxed);
    assert!(observer.poll(&Wet, &sink).await.is_err());
    assert!(sink.recorded.lock().unwrap().is_empty());
    observer.poll(&Wet, &sink).await.unwrap();
    assert_eq!(*sink.recorded.lock().unwrap(), [Notice::LeakDetected]);
}

#[derive(Default)]
struct Everyone {
    queued: Mutex<Vec<i64>>,
}

impl History for Everyone {
    async fn record(&self, _occurrence: Occurrence, _at: SystemTime) -> Result<()> {
        Ok(())
    }

    async fn open_incidents(&self) -> Result<Vec<OpenIncident>> {
        Ok(Vec::new())
    }

    async fn waiting(&self) -> Result<Option<Waiting>> {
        Ok(None)
    }

    async fn queued(&self, id: i64) -> Result<()> {
        self.queued.lock().unwrap().push(id);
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
struct Queued {
    broken: AtomicBool,
    channels: Mutex<Vec<NotificationChannel>>,
}

impl JobQueue for Queued {
    async fn enqueue(&self, jobs: Vec<NotificationDto>) -> Result<()> {
        ensure!(!self.broken.load(Ordering::Relaxed), "queue down");
        self.channels
            .lock()
            .unwrap()
            .extend(jobs.into_iter().map(|job| job.channel));
        Ok(())
    }
}

fn only_sms() -> SelectedNotifications<Everyone, Queued> {
    SelectedNotifications {
        preferences: Everyone::default(),
        available: Availability {
            sms: true,
            ..Availability::default()
        },
        queue: Queued::default(),
    }
}

fn missing(id: i64) -> Waiting {
    Waiting {
        id,
        alert: Notice::TelemetryMissing.into(),
        raised: SystemTime::now(),
    }
}

#[tokio::test]
async fn queues_only_channels_that_have_a_worker() {
    let notifications = only_sms();
    notifications.publish(missing(1)).await.unwrap();
    assert_eq!(
        *notifications.queue.channels.lock().unwrap(),
        [NotificationChannel::Sms]
    );
}

#[tokio::test]
async fn an_alert_stays_unsent_until_the_queue_accepts_it() {
    let notifications = only_sms();
    notifications.queue.broken.store(true, Ordering::Relaxed);
    assert!(notifications.publish(missing(7)).await.is_err());
    assert!(notifications.preferences.queued.lock().unwrap().is_empty());
    notifications.queue.broken.store(false, Ordering::Relaxed);
    notifications.publish(missing(7)).await.unwrap();
    assert_eq!(*notifications.preferences.queued.lock().unwrap(), [7]);
}

#[tokio::test]
async fn alerts_left_by_a_previous_observer_are_published() {
    let sink = Sink::default();
    let mut before_restart = observer();
    sink.fail_next.store(true, Ordering::Relaxed);
    assert!(before_restart.poll(&Wet, &sink).await.is_err());
    drop(before_restart);
    observer().courier.flush(&sink).await.unwrap();
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::LeakDetected]);
}

mod faults;
