use std::time::Duration;

use tokio::time::Instant;

use super::hold::BLIND_RETURN_HOLD;
use super::service::PumpService;
use super::state::{Activity, LevelInput, Output, State};
use crate::application::stored_record::RecordStatus;
use crate::domain::pump::{
    resume_verdict, Blocker, ChannelFault, LevelConditions, OperationKind, Phase, PumpId,
    ResumeVerdict, Step, Supervision,
};
use crate::ports::outbound::{Clock, PumpRecord, PumpStore};

#[derive(Debug, Clone, Copy, Default)]
pub struct RecordOutcome {
    pub changed: bool,
    pub on_changed: bool,
}

pub struct Observation {
    pub(super) flood_locked: bool,
    pub(super) phase: Option<Phase>,
    pub(super) return_forced_off: bool,
    pub(super) uv_forced_off: bool,
    pub(super) supervision_unavailable: bool,
    pub(super) checkpoint_failed: bool,
    pub(super) drain_history_unknown: bool,
    pub(super) system_drained: bool,
    pub(super) drain_allowed_when_drained: bool,
    pub(super) makeup_allowed_when_drained: bool,
    pub(super) return_allowed_when_drained: bool,
    pub(super) changed: bool,
}

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub fn observe(
        &self,
        levels: Option<LevelConditions>,
        elapsed: Duration,
        now: Instant,
    ) -> Observation {
        let observation = {
            let mut state = self.lock();
            state.level_input = LevelInput::Conditions(levels);
            self.observe_deferred(&mut state, levels, elapsed, now)
        };
        self.persist_pending();
        observation
    }

    pub(super) fn observe_deferred(
        &self,
        state: &mut State,
        levels: Option<LevelConditions>,
        elapsed: Duration,
        now: Instant,
    ) -> Observation {
        let epoch = self.clock.epoch_seconds();

        let elapsed_ms = elapsed.as_millis() as u64;
        let mut wall_elapsed_ms = if std::mem::take(&mut state.fresh_operation) {
            0
        } else {
            elapsed_ms
        };
        let mut operation_elapsed_ms = wall_elapsed_ms;

        if let Activity::Running(operation) = &state.activity {
            let channel_ran = |id: PumpId| state.outputs[id.index()].is_some_and(|o| o.on);

            let idle_channel = match operation.phase {
                Phase::Draining | Phase::Emptying => !channel_ran(PumpId::Drain),
                Phase::Refilling | Phase::BatchPumping => !channel_ran(PumpId::Makeup),
                Phase::Settling | Phase::BarrelFilling => false,
            };

            if idle_channel {
                operation_elapsed_ms = 0;
            }
        }

        for id in PumpId::ALL {
            let credited_ms = match state.reset_instant[id.index()].take() {
                Some(reset) => {
                    elapsed_ms.min(now.saturating_duration_since(reset).as_millis() as u64)
                }
                None => elapsed_ms,
            };

            if state.outputs[id.index()].is_some_and(|output| output.on) {
                state.runtime_ms[id.index()] += credited_ms;
            }
        }

        let mut changed = self.abort_on_flood(state);
        if let Activity::Resuming(checkpoint) = &state.activity {
            let checkpoint = checkpoint.clone();

            if state.resume_sync_epoch.is_none() {
                state.resume_sync_epoch = epoch;
            }

            let ready = !state.drained_blocks(checkpoint.operation.plan.kind)
                && checkpoint.operation.ready_to_resume(levels).is_ok()
                && state
                    .floats
                    .resume_blocker(checkpoint.operation.plan.kind, checkpoint.operation.phase)
                    .is_none()
                && state.supervision != Supervision::Unavailable;
            let verdict = if checkpoint.operation.resumed {
                ResumeVerdict::Suspend
            } else {
                resume_verdict(
                    checkpoint.checkpoint_at,
                    state.resume_sync_epoch,
                    self.clock.uptime_seconds(),
                    state.settings.resume_window_s,
                    ready,
                )
            };

            match verdict {
                ResumeVerdict::Wait => {}
                ResumeVerdict::Resume => {
                    let mut operation = checkpoint.operation.clone();
                    operation.resume();

                    match self.record_ahead(state, &operation, epoch) {
                        Ok(()) => {
                            tracing::info!(
                                kind = ?operation.plan.kind,
                                phase = ?operation.phase,
                                "pump operation resumed after a restart"
                            );
                            state.activity = Activity::Running(operation);
                            operation_elapsed_ms = 0;
                            wall_elapsed_ms = 0;
                        }
                        Err(reason) => {
                            tracing::error!(
                                kind = ?operation.plan.kind,
                                reason,
                                "pump operation not resumed, its checkpoint could not be stored"
                            );
                            state.activity = Activity::Suspended(checkpoint.operation);
                        }
                    }
                    changed = true;
                }
                ResumeVerdict::Suspend => {
                    tracing::warn!(
                        kind = ?checkpoint.operation.plan.kind,
                        "pump operation suspended after a restart"
                    );
                    state.activity = Activity::Suspended(checkpoint.operation);
                    changed = true;
                }
            }
        }

        let mut finished = None;
        let mut phase_changed = false;

        let floats = state.floats;
        let barrel = state.barrel;
        let supervision_unavailable = state.supervision == Supervision::Unavailable;
        if let Activity::Running(operation) = &mut state.activity {
            let drain = state.outputs[PumpId::Drain.index()];
            let step = if operation.plan.kind == OperationKind::FullFill {
                operation.advance_batch(
                    operation_elapsed_ms,
                    wall_elapsed_ms,
                    levels,
                    floats,
                    barrel,
                    supervision_unavailable,
                )
            } else if operation.phase == Phase::Settling
                && levels.is_some()
                && !drain.is_some_and(|output| !output.on && output.fault.is_none())
            {
                operation.wait_for_drain_off(wall_elapsed_ms, drain.is_some_and(|output| output.on))
            } else {
                operation.advance_floats(operation_elapsed_ms, wall_elapsed_ms, levels, floats)
            };
            match step {
                Step::Continue => {}
                Step::PhaseChanged => {
                    tracing::info!(phase = ?operation.phase, "pump operation phase");
                    phase_changed = true;
                }
                Step::Finished(result) => finished = Some((operation.clone(), result)),
            }
        }

        if phase_changed {
            state.pending.checkpoint = true;
            changed = true;
        }

        if let Some((operation, result)) = finished {
            self.finish(state, &operation, result, epoch, now);
            changed = true;
        }

        let return_forced_off = state.forced_off(PumpId::Return, now, epoch);
        let uv_forced_off = state.forced_off(PumpId::Uv, now, epoch);

        if state.pending.overrides {
            changed = true;
        }

        let records = self.records();
        let drain_history_unknown = self.clock.uptime_seconds() < BLIND_RETURN_HOLD.as_secs()
            && [PumpRecord::Checkpoint, PumpRecord::LastOperations]
                .iter()
                .any(|&record| records.get(record) != RecordStatus::Stored);
        let running = match &state.activity {
            Activity::Running(operation) => Some(operation.plan.kind),
            _ => None,
        };
        let phase = state.phase();
        Observation {
            drain_history_unknown,
            system_drained: state.system_drained,
            drain_allowed_when_drained: running == Some(OperationKind::FullDrain),
            makeup_allowed_when_drained: running == Some(OperationKind::FullFill),
            return_allowed_when_drained: running == Some(OperationKind::FullFill)
                && phase == Some(Phase::BatchPumping),
            flood_locked: state.flood.latched,
            phase,
            return_forced_off,
            uv_forced_off,
            supervision_unavailable: state.supervision == Supervision::Unavailable,
            checkpoint_failed: state.checkpoint_failed,
            changed,
        }
    }

    pub fn record(
        &self,
        id: PumpId,
        on: bool,
        fault: Option<ChannelFault>,
        blocked_by: Option<Blocker>,
    ) -> RecordOutcome {
        let next = Output {
            on,
            fault,
            blocked_by,
        };

        let mut state = self.lock();
        let previous = state.outputs[id.index()].replace(next);

        if id == PumpId::Drain && on && fault.is_none() {
            if let Activity::Running(operation) = &mut state.activity {
                if operation.phase == Phase::Draining && !operation.drain_switched {
                    operation.drain_switched = true;
                    state.pending.checkpoint = true;
                }
            }
        }

        RecordOutcome {
            changed: previous != Some(next),
            on_changed: previous.map(|output| output.on) != Some(on),
        }
    }
}

#[cfg(test)]
mod resume_tests;
#[cfg(test)]
mod tests;
