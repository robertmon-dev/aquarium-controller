use std::time::Duration;
use tokio::time::{interval, sleep, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::application::{Courier, Observer};
use crate::ports::{Notifications, TelemetrySource};

pub async fn run(
    source: impl TelemetrySource,
    notifications: impl Notifications + Sync,
    (observer, courier): (Observer, Courier),
    every: Duration,
    stop: CancellationToken,
) {
    tokio::join!(
        observe(source, &notifications, observer, every, stop.clone()),
        deliver(&notifications, courier, every, stop),
    );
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
    while courier.arrival().await {
        let Err(error) = courier.flush(notifications).await else {
            continue;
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
