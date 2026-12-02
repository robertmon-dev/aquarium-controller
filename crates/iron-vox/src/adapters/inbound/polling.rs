use std::time::Duration;
use tokio::time::{interval, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::application::Observer;
use crate::ports::{Notifications, TelemetrySource};

pub async fn run(
    source: impl TelemetrySource,
    notifications: impl Notifications,
    stop: CancellationToken,
) {
    let mut observer = Observer::default();
    let mut timer = interval(Duration::from_secs(30));
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            _ = timer.tick() => {}
        }
        if let Err(error) = observer.poll(&source, &notifications).await {
            eprintln!("Iron Vox: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests;
