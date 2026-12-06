use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::MissedTickBehavior;

use super::super::sleep_until_some;
use super::LightingService;
use crate::application::supervision::Heartbeat;
use crate::domain::lighting::{resolve, ChannelLevels, LightingSchedule};
use crate::domain::metrics::{LightingMetricsDto, LightingProfile};
use crate::ports::inbound::LightingControl;
use crate::ports::outbound::{Clock, LightingOutputs, LightingPersistence};

pub async fn lighting_loop<C, O, P>(
    clock: C,
    service: Arc<LightingService<P>>,
    mut outputs: O,
    republish: Arc<Notify>,
    interval: Duration,
    heartbeat: Heartbeat,
) where
    C: Clock,
    O: LightingOutputs,
    P: LightingPersistence,
{
    let schedule = LightingSchedule::new();
    let changes = service.change_signal();
    let mut applied: Option<ChannelLevels> = None;
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        heartbeat.beat();
        let palette = service.palette();
        let scheduled = match (clock.local_minute_of_day(), clock.local_month()) {
            (Some(minute), Some(month)) => schedule.evaluate(minute, month, &palette),
            _ => LightingMetricsDto::scheduled(LightingProfile::Off, ChannelLevels::OFF),
        };
        let active = service.current_override();
        let resolved = resolve(scheduled, active.as_ref(), &palette);

        if applied != Some(resolved.channels) {
            match outputs.set_levels(resolved.channels) {
                Ok(()) => applied = Some(resolved.channels),
                Err(error) => {
                    applied = None;
                    tracing::warn!(%error, "failed to update lighting outputs");
                }
            }
        }

        if applied == Some(resolved.channels) && service.publish(resolved) {
            republish.notify_one();
        }

        let wake_at = service.override_expiry();

        tokio::select! {
            biased;
            () = changes.notified() => {}
            () = sleep_until_some(wake_at) => {}
            _ = ticker.tick() => {}
        }
    }
}
