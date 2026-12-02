use std::time::Duration;
use tokio::time::{interval, sleep, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::application::{Courier, Observer};
use crate::ports::{Notifications, TelemetrySource};

const DRAIN_AFTER_STOP: Duration = Duration::from_secs(5);

pub async fn run(
    source: impl TelemetrySource,
    notifications: impl Notifications + Sync,
    (observer, courier): (Observer, Courier),
    every: Duration,
    stop: CancellationToken,
) {
    let observing = observe(source, &notifications, observer, every, stop.clone());
    let delivering = async {
        tokio::select! {
            _ = deliver(&notifications, courier, every, stop.clone()) => {}
            _ = drain_expired(&stop) => {}
        }
    };
    tokio::join!(observing, delivering);
}

async fn drain_expired(stop: &CancellationToken) {
    stop.cancelled().await;
    sleep(DRAIN_AFTER_STOP).await;
}

async fn observe(
    source: impl TelemetrySource,
    notifications: &(impl Notifications + Sync),
    mut observer: Observer,
    every: Duration,
    stop: CancellationToken,
) {
    let mut timer = interval(every);
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            _ = timer.tick() => {}
        }
        if let Err(error) = observer.poll(&source, notifications).await {
            eprintln!("Iron Vox: {error:#}");
        }
    }
}

async fn deliver(
    notifications: &(impl Notifications + Sync),
    mut courier: Courier,
    retry_after: Duration,
    stop: CancellationToken,
) {
    loop {
        let Err(error) = courier.flush(notifications).await else {
            if courier.arrival().await {
                continue;
            }
            return;
        };
        eprintln!("Iron Vox: {error:#}");
        tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            _ = sleep(retry_after) => {}
        }
    }
}

#[cfg(test)]
mod tests;
