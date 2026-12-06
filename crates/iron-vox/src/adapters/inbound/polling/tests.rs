use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use tokio::sync::mpsc;
use tokio::time::{sleep, Instant};

use super::*;
use crate::application::{Courier, Observer};
use crate::domain::{
    AlarmLimits, Alert, Notice, Occurrence, OpenIncident, Reading, Telemetry, Thresholds,
};
use crate::ports::Waiting;

struct SlowSource(mpsc::UnboundedSender<Instant>);

impl TelemetrySource for SlowSource {
    async fn observe(&self) -> anyhow::Result<Reading> {
        self.0.send(Instant::now())?;
        sleep(Duration::from_secs(4)).await;
        Ok(Telemetry::Missing.into())
    }
}

#[derive(Default)]
struct Unsent(Mutex<Vec<Waiting>>);

impl Unsent {
    fn add(&self, alert: Alert, raised: SystemTime) {
        let mut waiting = self.0.lock().unwrap();
        let id = waiting.len() as i64;
        waiting.push(Waiting { id, alert, raised });
    }

    fn first(&self) -> Option<Waiting> {
        self.0.lock().unwrap().first().copied()
    }
}

struct Sink(mpsc::UnboundedSender<Notice>, Unsent);

fn sink(notices: mpsc::UnboundedSender<Notice>) -> Sink {
    Sink(notices, Unsent::default())
}

impl Notifications for Sink {
    async fn record(&self, occurrence: Occurrence, raised: SystemTime) -> anyhow::Result<()> {
        let Some(alert) = occurrence.raised() else {
            return Ok(());
        };
        self.1.add(alert, raised);
        Ok(())
    }

    async fn open_incidents(&self) -> anyhow::Result<Vec<OpenIncident>> {
        Ok(Vec::new())
    }

    async fn waiting(&self) -> anyhow::Result<Option<Waiting>> {
        Ok(self.1.first())
    }

    async fn publish(&self, next: Waiting) -> anyhow::Result<()> {
        self.0.send(next.alert.notice)?;
        self.1 .0.lock().unwrap().retain(|kept| kept.id != next.id);
        Ok(())
    }
}

fn observer() -> (Observer, Courier) {
    let thresholds = Thresholds {
        outage_after: Duration::from_secs(300),
        recovery_after: Duration::ZERO,
        stall_after: Duration::from_secs(60),
    };
    let alarms = AlarmLimits {
        min_c: 24.0,
        max_c: 29.0,
        alert_after: Duration::ZERO,
        recovery_after: Duration::ZERO,
        stall_after: Duration::from_secs(60),
        remind_every: None,
    };
    Observer::new(thresholds, alarms)
}

fn start(source: SlowSource, sink: Sink, stop: CancellationToken) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run(source, sink, observer(), Duration::from_secs(30), stop))
}

#[tokio::test(start_paused = true)]
async fn poll_duration_does_not_shift_the_next_tick() {
    let (ticks, mut observed) = mpsc::unbounded_channel();
    let (notices, _received) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let task = start(SlowSource(ticks), sink(notices), stop.clone());
    let first = observed.recv().await.unwrap();
    let next = observed.recv().await.unwrap();
    assert_eq!(next - first, Duration::from_secs(30));
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn shutdown_finishes_the_current_poll_and_stops_before_the_next() {
    let (ticks, mut observed) = mpsc::unbounded_channel();
    let (notices, mut received) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let task = start(SlowSource(ticks), sink(notices), stop.clone());
    observed.recv().await.unwrap();
    stop.cancel();
    task.await.unwrap();
    assert_eq!(received.recv().await, Some(Notice::TelemetryMissing));
    assert_eq!(observed.recv().await, None);
}

#[derive(Default)]
struct StuckSink(Unsent);

impl Notifications for StuckSink {
    async fn record(&self, occurrence: Occurrence, raised: SystemTime) -> anyhow::Result<()> {
        let Some(alert) = occurrence.raised() else {
            return Ok(());
        };
        self.0.add(alert, raised);
        Ok(())
    }

    async fn open_incidents(&self) -> anyhow::Result<Vec<OpenIncident>> {
        Ok(Vec::new())
    }

    async fn waiting(&self) -> anyhow::Result<Option<Waiting>> {
        Ok(self.0.first())
    }

    async fn publish(&self, _next: Waiting) -> anyhow::Result<()> {
        std::future::pending().await
    }
}

#[tokio::test(start_paused = true)]
async fn a_publication_that_hangs_does_not_delay_the_next_poll() {
    let (ticks, mut observed) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let observer = observer();
    let task = tokio::spawn(run(
        SlowSource(ticks),
        StuckSink::default(),
        observer,
        Duration::from_secs(30),
        stop,
    ));
    let first = observed.recv().await.unwrap();
    let next = tokio::time::timeout(Duration::from_secs(120), observed.recv())
        .await
        .expect("polling stopped");
    assert_eq!(next.unwrap() - first, Duration::from_secs(30));
    task.abort();
}

struct FailsOnce(AtomicBool, Sink);

impl Notifications for FailsOnce {
    async fn record(&self, occurrence: Occurrence, raised: SystemTime) -> anyhow::Result<()> {
        self.1.record(occurrence, raised).await
    }

    async fn open_incidents(&self) -> anyhow::Result<Vec<OpenIncident>> {
        Ok(Vec::new())
    }

    async fn waiting(&self) -> anyhow::Result<Option<Waiting>> {
        self.1.waiting().await
    }

    async fn publish(&self, next: Waiting) -> anyhow::Result<()> {
        anyhow::ensure!(self.0.swap(true, Ordering::Relaxed), "queue down");
        self.1.publish(next).await
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_publication_is_retried_after_one_interval() {
    let (ticks, _observed) = mpsc::unbounded_channel();
    let (notices, mut received) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let sink = FailsOnce(AtomicBool::new(false), sink(notices));
    let started = Instant::now();
    let task = tokio::spawn(run(
        SlowSource(ticks),
        sink,
        observer(),
        Duration::from_secs(30),
        stop.clone(),
    ));
    assert_eq!(received.recv().await, Some(Notice::TelemetryMissing));
    assert_eq!(started.elapsed(), Duration::from_secs(34));
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn shutdown_does_not_wait_for_the_next_retry() {
    let (ticks, mut observed) = mpsc::unbounded_channel();
    let (notices, _received) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let sink = FailsOnce(AtomicBool::new(false), sink(notices));
    let task = tokio::spawn(run(
        SlowSource(ticks),
        sink,
        observer(),
        Duration::from_secs(3600),
        stop.clone(),
    ));
    observed.recv().await.unwrap();
    sleep(Duration::from_secs(10)).await;
    let stopped = Instant::now();
    stop.cancel();
    task.await.unwrap();
    assert_eq!(stopped.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn alerts_waiting_at_start_are_published_before_the_first_poll_ends() {
    let (ticks, _observed) = mpsc::unbounded_channel();
    let (notices, mut received) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let left_behind = sink(notices);
    left_behind
        .1
        .add(Notice::LeakDetected.into(), SystemTime::now());
    let started = Instant::now();
    let task = tokio::spawn(run(
        SlowSource(ticks),
        left_behind,
        observer(),
        Duration::from_secs(30),
        stop.clone(),
    ));
    assert_eq!(received.recv().await, Some(Notice::LeakDetected));
    assert_eq!(started.elapsed(), Duration::ZERO);
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn shutdown_abandons_a_publication_that_hangs() {
    let (ticks, mut observed) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let task = tokio::spawn(run(
        SlowSource(ticks),
        StuckSink::default(),
        observer(),
        Duration::from_secs(30),
        stop.clone(),
    ));
    observed.recv().await.unwrap();
    sleep(Duration::from_secs(10)).await;
    let stopped = Instant::now();
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(60), task)
        .await
        .expect("shutdown hung")
        .unwrap();
    assert_eq!(stopped.elapsed(), Duration::from_secs(5));
}
