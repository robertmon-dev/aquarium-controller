use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{watch, Notify};
use tokio::time::{Instant, MissedTickBehavior};

use super::follow_up::FollowUpWatch;
use super::service::PumpService;
use super::state::{Activity, LevelInput};
use super::watches::{CirculationWatch, ReturnLockout};
use crate::application::floats::FloatFeed;
use crate::application::supervision::Heartbeat;
use crate::domain::floats::{FloatConditions, FloatWatch, SumpMinHold};
use crate::domain::pump::{decide, Blocker, ChannelDecision, ChannelFault, DecisionInput, PumpId};
use crate::domain::reservoir::BarrelBatch;
use crate::domain::water::{HarnessWatch, WaterLevelSnapshot};
use crate::ports::outbound::{
    BarrelHoldSource, BarrelOffConfirmation, Clock, LevelSample, PumpOutputs, PumpStore,
};

#[derive(Debug, Clone, Copy)]
pub struct PumpTiming {
    pub return_restart_delay: Duration,
    pub level_stale: Duration,
    pub tick: Duration,
    pub checkpoint_interval: Duration,
    pub runtime_flush: Duration,
}

impl PumpTiming {
    pub const BARREL_PHASE_CEILING: Duration = Duration::from_secs(4 * 3600);

    pub const DEFAULT: Self = Self {
        return_restart_delay: Duration::from_secs(30),
        level_stale: Duration::from_secs(1),
        tick: Duration::from_secs(1),
        checkpoint_interval: Duration::from_secs(3),
        runtime_flush: Duration::from_secs(600),
    };
}

pub struct PumpController<O, S, C> {
    outputs: O,
    service: Arc<PumpService<S, C>>,
    timing: PumpTiming,
    lockout: ReturnLockout,
    circulation: CirculationWatch,
    harness: HarnessWatch,
    floats: FloatFeed,
    barrel: Option<Arc<dyn BarrelOffConfirmation + Send + Sync>>,
    float_hold: SumpMinHold,
    float_watch: FloatWatch,
    follow_up: FollowUpWatch,
    last_tick: Option<Instant>,
    last_checkpoint: Option<Instant>,
    last_flush: Option<Instant>,
    possibly_on: [bool; 4],
}

const fn opposite_mover(id: PumpId) -> Option<PumpId> {
    match id {
        PumpId::Makeup => Some(PumpId::Drain),
        PumpId::Drain => Some(PumpId::Makeup),
        PumpId::Return | PumpId::Uv => None,
    }
}

impl<O: PumpOutputs, S: PumpStore, C: Clock> PumpController<O, S, C> {
    pub fn new(outputs: O, service: Arc<PumpService<S, C>>, timing: PumpTiming) -> Self {
        Self {
            outputs,
            service,
            timing,
            lockout: ReturnLockout::default(),
            circulation: CirculationWatch::default(),
            harness: HarnessWatch::default(),
            floats: FloatFeed::default(),
            barrel: None,
            float_hold: SumpMinHold::default(),
            float_watch: FloatWatch::default(),
            follow_up: FollowUpWatch::default(),
            last_tick: None,
            last_checkpoint: None,
            last_flush: None,
            possibly_on: PumpId::ALL.map(PumpId::fail_safe_on),
        }
    }

    pub fn with_floats(mut self, floats: FloatFeed) -> Self {
        self.floats = floats;
        self
    }

    pub fn with_barrel(mut self, barrel: Arc<dyn BarrelOffConfirmation + Send + Sync>) -> Self {
        self.barrel = Some(barrel);
        self
    }

    pub fn tick(&mut self, snapshot: Option<&WaterLevelSnapshot>, now: Instant) -> bool {
        let elapsed = self
            .last_tick
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        self.last_tick = Some(now);

        let suspect = self.harness.update(snapshot, elapsed);
        let suspect_changed = self.service.report_level_sensors(suspect);
        let input = snapshot
            .filter(|_| !suspect)
            .cloned()
            .map_or(LevelInput::Conditions(None), LevelInput::Snapshot);
        let raw_floats = FloatConditions::from_input(self.floats.input(now));
        let floats = self.float_hold.apply(raw_floats, elapsed);
        let barrel = self
            .barrel
            .as_ref()
            .map_or(BarrelBatch::Waiting, |barrel| barrel.batch());
        let (started, levels, observed, suspects_changed) = {
            let mut state = self.service.lock();
            state.floats = floats;
            state.barrel = barrel;
            let suspects = self.float_watch.update(
                raw_floats,
                snapshot.filter(|_| !suspect),
                state.settings.refill_stop_sensor,
                elapsed,
            );
            let suspects_changed = state.float_suspects != suspects;
            state.float_suspects = suspects;
            let (mut started, levels) = self
                .service
                .fire_due_windows_deferred(&mut state, input, now);
            let ready = matches!(state.activity, Activity::Idle)
                && state.last.refill_pending.is_some()
                && !suspect
                && snapshot.is_some_and(WaterLevelSnapshot::all_healthy)
                && !floats.unavailable
                && !floats.sump_max
                && !floats.reservoir_min
                && levels.is_some_and(|levels| !levels.reservoir_empty);
            if self.follow_up.due(ready, elapsed) {
                started |= self.service.start_follow_up(&mut state, now);
            }
            let observed = self
                .service
                .observe_deferred(&mut state, levels, elapsed, now);
            (started, levels, observed, suspects_changed)
        };
        let locked_out = self
            .lockout
            .update(levels, now, self.timing.return_restart_delay);
        let starved = self.circulation.update(
            levels
                .map(|levels| levels.sump_low || floats.sump_min)
                .or(floats.sump_min.then_some(true)),
            observed.phase.is_some(),
            now,
        );
        let starvation_changed = self.service.report_circulation(starved);
        let return_held_after_drain = self.service.hold_return_after_drain(levels.is_none(), now);

        let mut decisions = decide(DecisionInput {
            flood_locked: observed.flood_locked,
            levels,
            return_locked_out: locked_out && !suspect,
            return_forced_off: observed.return_forced_off,
            uv_forced_off: observed.uv_forced_off,
            phase: observed.phase,
            return_held_after_drain,
            supervision_unavailable: observed.supervision_unavailable,
            checkpoint_failed: observed.checkpoint_failed,
            drain_history_unknown: observed.drain_history_unknown,
            floats,
            system_drained: observed.system_drained,
            drain_allowed_when_drained: observed.drain_allowed_when_drained,
            makeup_allowed_when_drained: observed.makeup_allowed_when_drained,
            return_allowed_when_drained: observed.return_allowed_when_drained,
        });

        let barrel_busy = self.barrel_busy();
        let mut driven: [(bool, Option<ChannelFault>); 4] = [(false, None); 4];
        for id in PumpId::ALL {
            if !decisions[id.index()].on {
                driven[id.index()] = self.drive(id, false);
            }
        }

        for id in PumpId::ALL {
            let decision = &mut decisions[id.index()];
            if !decision.on {
                continue;
            }

            let return_unavailable =
                id == PumpId::Uv && driven[PumpId::Return.index()] != (true, None);
            let still_running = |other: PumpId| {
                let (on, fault) = driven[other.index()];
                on || fault.is_some()
            };
            let interlocked = (barrel_busy && opposite_mover(id).is_some())
                || opposite_mover(id).is_some_and(still_running)
                || (id == PumpId::Drain && still_running(PumpId::Return))
                || (id == PumpId::Return && still_running(PumpId::Drain));

            if return_unavailable || interlocked {
                *decision = ChannelDecision {
                    on: false,
                    blocked_by: Some(if return_unavailable {
                        Blocker::ReturnOff
                    } else {
                        Blocker::Interlock
                    }),
                };
                driven[id.index()] = self.drive(id, false);
            } else {
                driven[id.index()] = self.drive(id, true);
            }
        }

        let mut outputs_changed = false;
        let mut on_changed = false;
        for id in PumpId::ALL {
            let (on, fault) = driven[id.index()];
            let outcome = self
                .service
                .record(id, on, fault, decisions[id.index()].blocked_by);
            outputs_changed |= outcome.changed;
            on_changed |= outcome.on_changed;
        }

        let last_checkpoint = *self.last_checkpoint.get_or_insert(now);
        let checkpoint_due =
            now.saturating_duration_since(last_checkpoint) >= self.timing.checkpoint_interval;
        if checkpoint_due {
            self.last_checkpoint = Some(now);
        }
        if !self.service.persist_progress(checkpoint_due) {
            for id in [PumpId::Drain, PumpId::Makeup] {
                if self.possibly_on[id.index()] {
                    let (on, fault) = self.drive(id, false);
                    let outcome =
                        self.service
                            .record(id, on, fault, Some(Blocker::StorageUnavailable));
                    outputs_changed |= outcome.changed;
                    on_changed |= outcome.on_changed;
                }
            }
        }
        let last_flush = *self.last_flush.get_or_insert(now);
        if on_changed || now.saturating_duration_since(last_flush) >= self.timing.runtime_flush {
            self.service.flush_runtime();
            self.last_flush = Some(now);
        }

        started
            || observed.changed
            || outputs_changed
            || starvation_changed
            || suspect_changed
            || suspects_changed
    }

    pub fn tick_flood_only(&mut self, latched: bool, released_on: [bool; 4]) -> bool {
        let mut changed = false;
        let mut return_running = false;
        for id in PumpId::ALL {
            let blocked_by = if latched {
                Some(Blocker::Leak)
            } else if id == PumpId::Uv && released_on[id.index()] && !return_running {
                Some(Blocker::ReturnOff)
            } else {
                None
            };
            let (on, fault) = self.drive(id, blocked_by.is_none() && released_on[id.index()]);
            if id == PumpId::Return {
                return_running = on && fault.is_none();
            }
            changed |= self.service.record(id, on, fault, blocked_by).changed;
        }
        changed
    }

    fn barrel_busy(&self) -> bool {
        let hold = self.service.barrel_hold();
        self.barrel.as_ref().is_some_and(|barrel| {
            (hold.holds_inlets() && !barrel.inlets_confirmed_off())
                || (hold.holds_mixer() && !barrel.mixer_confirmed_off())
        })
    }

    fn drive(&mut self, id: PumpId, on: bool) -> (bool, Option<ChannelFault>) {
        match self.outputs.set(id, on) {
            Ok(()) => {
                self.possibly_on[id.index()] = on;
                (on, None)
            }
            Err(reason) => {
                tracing::error!(pump = id.name(), on, reason, "pump output failed");
                (
                    self.possibly_on[id.index()],
                    Some(ChannelFault::OutputError),
                )
            }
        }
    }
}

pub async fn pump_loop<O, S, C>(
    mut controller: PumpController<O, S, C>,
    mut levels: watch::Receiver<Option<LevelSample>>,
    api_changed: Arc<Notify>,
    republish: Arc<Notify>,
    timing: PumpTiming,
    heartbeat: Heartbeat,
) where
    O: PumpOutputs,
    S: PumpStore,
    C: Clock,
{
    let mut latest: Option<LevelSample> = None;
    let mut closed = false;
    let mut ticker = tokio::time::interval(timing.tick);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        heartbeat.beat();

        let api_wake = tokio::select! {
            received = levels.changed(), if !closed => {
                match received {
                    Ok(()) => latest = levels.borrow_and_update().clone(),
                    Err(_) => {
                        closed = true;
                        latest = None;
                    }
                }
                false
            }
            () = api_changed.notified() => true,
            _ = ticker.tick() => false,
        };

        let now = Instant::now();
        let fresh = latest
            .as_ref()
            .filter(|sample| now.saturating_duration_since(sample.measured_at) < timing.level_stale)
            .map(|sample| &sample.levels);

        if controller.tick(fresh, now) || api_wake {
            republish.notify_one();
        }
    }
}

#[cfg(test)]
mod float_tests;
#[cfg(test)]
mod follow_up_tests;
#[cfg(test)]
mod interlock_tests;
#[cfg(test)]
mod tests;
