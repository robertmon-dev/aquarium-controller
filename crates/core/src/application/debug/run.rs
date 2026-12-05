use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use tokio::time::{Instant, MissedTickBehavior};

use super::conditions::{DebugSources, DebugTiming};
use super::DebugOutputs;
use crate::ports::outbound::{DebugHardware, FloodProbeSource, WaterLevelSource};

pub async fn debug_loop<W, F, L>(
    service: Arc<DebugOutputs<W>>,
    sources: DebugSources<F, L>,
    timing: DebugTiming,
    heartbeat: Arc<AtomicU32>,
) where
    W: DebugHardware,
    F: FloodProbeSource,
    L: WaterLevelSource,
{
    let mut ticker = tokio::time::interval(timing.interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        let now = Instant::now();
        service.observe(sources.read(now, &timing));
        service.tick(now);
        heartbeat.fetch_add(1, Ordering::Relaxed);
    }
}
