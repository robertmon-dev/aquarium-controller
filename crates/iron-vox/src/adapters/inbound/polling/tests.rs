use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use tokio::sync::mpsc;
use tokio::time::{sleep, Instant};

use super::*;
use crate::application::{Courier, Observer};
use crate::domain::{AlarmLimits, Alert, Notice, Reading, Telemetry, Thresholds};

struct SlowSource(mpsc::UnboundedSender<Instant>);

impl TelemetrySource for SlowSource {
    async fn observe(&self) -> anyhow::Result<Reading> {
        self.0.send(Instant::now())?;
        sleep(Duration::from_secs(4)).await;
        Ok(Telemetry::Missing.into())
    }
}

struct Sink(mpsc::UnboundedSender<Notice>);

impl Notifications for Sink {
    async fn record(&self, _alert: Alert, _raised: SystemTime) -> anyhow::Result<()> {
        Ok(())
    }

    async fn publish(&self, alert: Alert, _raised: SystemTime) -> anyhow::Result<()> {
        self.0.send(alert.notice)?;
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
    let task = start(SlowSource(ticks), Sink(notices), stop.clone());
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
    let task = start(SlowSource(ticks), Sink(notices), stop.clone());
    observed.recv().await.unwrap();
    stop.cancel();
    task.await.unwrap();
    assert_eq!(received.recv().await, Some(Notice::TelemetryMissing));
    assert_eq!(observed.recv().await, None);
}

struct StuckSink;

impl Notifications for StuckSink {
    async fn record(&self, _alert: Alert, _raised: SystemTime) -> anyhow::Result<()> {
        Ok(())
    }

    async fn publish(&self, _alert: Alert, _raised: SystemTime) -> anyhow::Result<()> {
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
        StuckSink,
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
    async fn record(&self, _alert: Alert, _raised: SystemTime) -> anyhow::Result<()> {
        Ok(())
    }

    async fn publish(&self, alert: Alert, raised: SystemTime) -> anyhow::Result<()> {
        anyhow::ensure!(self.0.swap(true, Ordering::Relaxed), "queue down");
        self.1.publish(alert, raised).await
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_publication_is_retried_after_one_interval() {
    let (ticks, _observed) = mpsc::unbounded_channel();
    let (notices, mut received) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let sink = FailsOnce(AtomicBool::new(false), Sink(notices));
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
    let sink = FailsOnce(AtomicBool::new(false), Sink(notices));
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
