use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{watch, Notify};
use tokio::time::{Instant, MissedTickBehavior};

use super::{Co2Controller, Co2Observation};
use crate::application::sleep_until_some;
use crate::domain::co2::{plausible_ph, Co2Conditions, LocalTime};
use crate::domain::metrics::TankTelemetryDto;
use crate::ports::outbound::{Clock, Co2Persistence, Co2Valve, PhSample};

#[derive(Debug, Clone, Copy)]
pub struct Co2Timing {
    pub stale_check: Duration,
    pub snapshot_stale: Duration,
    pub ph_stale: Duration,
}

#[allow(clippy::too_many_arguments)]
pub async fn co2_loop<V, P, C>(
    mut controller: Co2Controller<V, P>,
    mut snapshots: watch::Receiver<TankTelemetryDto>,
    mut ph_samples: watch::Receiver<Option<PhSample>>,
    clock: C,
    timing: Co2Timing,
    api_changed: Arc<Notify>,
    republish: Arc<Notify>,
    heartbeat: Arc<AtomicU32>,
) where
    V: Co2Valve,
    P: Co2Persistence,
    C: Clock,
{
    let mut snapshot = snapshots.borrow_and_update().clone();
    let mut received_at: Option<Instant> = None;
    let mut ph = valid(*ph_samples.borrow_and_update());
    let mut snapshots_closed = false;
    let mut ph_closed = false;
    let mut announce = false;
    let mut ticker =
        tokio::time::interval_at(Instant::now() + timing.stale_check, timing.stale_check);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        heartbeat.fetch_add(1, Ordering::Relaxed);

        let now = Instant::now();
        let snapshot_valid_until = received_at.map(|at| at + timing.snapshot_stale);
        let ph_valid_until = ph.map(|reading| reading.measured_at + timing.ph_stale);
        let observation = Co2Observation {
            conditions: Co2Conditions::from_snapshot(
                &snapshot,
                ph.map(|reading| reading.ph),
                snapshot_valid_until.is_some(),
            ),
            snapshot_valid_until,
            ph_valid_until,
        };

        controller
            .service
            .observe(observation, now, clock.epoch_seconds());

        if controller.tick(local_time(&clock), now) || announce {
            republish.notify_one();
        }

        let wake_at = [
            snapshot_valid_until,
            ph_valid_until,
            controller.service.next_override_expiry(),
        ]
        .into_iter()
        .flatten()
        .filter(|at| *at > now)
        .min();

        announce = tokio::select! {
            biased;
            received = snapshots.changed(), if !snapshots_closed => {
                match received {
                    Ok(()) => {
                        snapshot = snapshots.borrow_and_update().clone();
                        received_at = Some(Instant::now());
                    }
                    Err(_) => {
                        snapshots_closed = true;
                        received_at = None;
                    }
                }
                false
            }
            received = ph_samples.changed(), if !ph_closed => {
                match received {
                    Ok(()) => {
                        if let Some(reading) = valid(*ph_samples.borrow_and_update()) {
                            ph = Some(reading);
                        }
                    }
                    Err(_) => ph_closed = true,
                }
                false
            }
            () = api_changed.notified() => true,
            () = sleep_until_some(wake_at) => false,
            _ = ticker.tick() => false,
        };
    }
}

#[derive(Debug, Clone, Copy)]
struct PhReading {
    ph: f32,
    measured_at: Instant,
}

fn valid(sample: Option<PhSample>) -> Option<PhReading> {
    let sample = sample?;

    Some(PhReading {
        ph: plausible_ph(sample.ph?)?,
        measured_at: sample.measured_at,
    })
}

fn local_time(clock: &impl Clock) -> Option<LocalTime> {
    Some(LocalTime {
        minute: clock.local_minute_of_day()?,
        month: clock.local_month()?,
    })
}
