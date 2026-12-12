use std::time::Duration;

use tokio::time::Instant;

use super::persistence::UNREAD;
use super::schedule::Schedule;
use super::service::PumpService;
use super::state::{Activity, Expiry, State};
use crate::application::stored_record::RecordStatus;
use crate::domain::flood::FloodStatus;
use crate::domain::pump::{
    validate_override, validate_top_off, Blocker, ChannelStatus, OperationKind, OperationPlan,
    OperationRecord, OperationResult, OverrideError, PumpId, PumpSettings, PumpSettingsPatch,
    PumpsStatus, PumpsTelemetry, Supervision, WaterChangePlan,
};
use crate::domain::reservoir::BarrelHold;
use crate::domain::water::WaterLevelRole;
use crate::ports::inbound::{
    CancelError, FloodResetError, PumpControl, PumpSettingsError, StartError,
};
use crate::ports::outbound::{BarrelHoldSource, Clock, PumpRecord, PumpStatusSource, PumpStore};

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    fn store_overrides(
        &self,
        state: &mut State,
        slot: usize,
        previous: Option<Expiry>,
    ) -> Result<(), OverrideError> {
        match self.write(PumpRecord::Overrides, &state.stored_overrides()) {
            Ok(()) => {
                state.pending.overrides = false;
                state.pending.override_retry = false;
                state.override_write_reported = false;
                Ok(())
            }
            Err(UNREAD) => {
                state.pending.override_retry = true;
                Ok(())
            }
            Err(reason) => {
                state.overrides[slot] = previous;
                tracing::error!(
                    record = PumpRecord::Overrides.key(),
                    reason,
                    "override not stored"
                );
                Err(OverrideError::NotPersisted(reason))
            }
        }
    }
}

impl<S: PumpStore, C: Clock> PumpControl for PumpService<S, C> {
    fn status(&self) -> PumpsStatus {
        let now = Instant::now();
        let epoch = self.clock.epoch_seconds();
        let mut state = self.lock();

        PumpsStatus {
            channels: state.channels(now, epoch),
            operation: state.operation_status(),
            last_top_off: state.last.top_off,
            last_water_change: state.last.water_change,
            last_full_drain: state.last.full_drain,
            last_full_fill: state.last.full_fill,
            system_drained: state.system_drained,
            last_skipped: state.last_skipped,
            circulation_starved: state.circulation_starved,
            level_sensors_suspect: state.level_sensors_suspect,
            return_held_after_drain: state.return_held_after_drain,
            refill_pending: state.last.refill_pending.is_some(),
            invalidation_pending: state.invalidation_pending(),
            supervision: state.supervision,
        }
    }

    fn settings(&self) -> PumpSettings {
        self.lock().settings.clone()
    }

    fn apply_settings(&self, patch: PumpSettingsPatch) -> Result<PumpSettings, PumpSettingsError> {
        let candidate = {
            let mut state = self.lock();
            self.recover(&mut state);
            let candidate = patch.merge_onto(&state.settings);

            candidate.validate().map_err(PumpSettingsError::Invalid)?;
            self.write(PumpRecord::Settings, &candidate)
                .map_err(PumpSettingsError::NotPersisted)?;

            state.schedule = Schedule::compile(&candidate, Some(&state.schedule));
            state.settings = candidate.clone();
            candidate
        };

        self.notify.notify_one();

        Ok(candidate)
    }

    fn set_override(
        &self,
        id: PumpId,
        duration_s: Option<u32>,
    ) -> Result<ChannelStatus, OverrideError> {
        validate_override(id, duration_s)?;
        let slot = id.override_slot().ok_or(OverrideError::NotOverridable)?;
        if !self.control_running {
            return Err(OverrideError::ControlStopped);
        }

        let now = Instant::now();
        let epoch = self.clock.epoch_seconds();
        let expiry = match (duration_s, epoch) {
            (None, _) => Expiry::Never,
            (Some(seconds), Some(epoch)) => Expiry::Timed {
                at: epoch + u64::from(seconds),
                deadline: now + Duration::from_secs(seconds.into()),
            },
            (Some(seconds), None) => {
                tracing::warn!(
                    pump = id.name(),
                    "override set without time sync will not survive a restart"
                );
                Expiry::At(now + Duration::from_secs(seconds.into()))
            }
        };

        let status = {
            let mut state = self.lock();
            self.recover(&mut state);
            let previous = state.overrides[slot].replace(expiry);
            state.override_touched[slot] = true;

            if expiry.stored().is_some() || previous.and_then(Expiry::stored).is_some() {
                self.store_overrides(&mut state, slot, previous)?;
            }

            state.channel(id, now, epoch)
        };

        self.notify.notify_one();

        Ok(status)
    }

    fn clear_override(&self, id: PumpId) -> Result<(), OverrideError> {
        let slot = id.override_slot().ok_or(OverrideError::NotOverridable)?;

        {
            let mut state = self.lock();
            self.recover(&mut state);
            let previous = state.overrides[slot].take();
            state.override_touched[slot] = true;

            if previous.and_then(Expiry::stored).is_some()
                || state.pending.overrides
                || state.pending.override_retry
                || self.records().get(PumpRecord::Overrides) == RecordStatus::Unread
            {
                self.store_overrides(&mut state, slot, previous)?;
            }
        }

        self.notify.notify_one();

        Ok(())
    }

    fn reset_runtime(&self, id: PumpId) {
        self.reset_runtime_at(id, Instant::now());
    }

    fn reset_flood(&self) -> Result<(), FloodResetError> {
        self.acknowledge_flood()
    }

    fn start_top_off(&self, duration_s: u32) -> Result<(), StartError> {
        validate_top_off(duration_s).map_err(StartError::Invalid)?;
        self.start(OperationPlan::top_off(duration_s))
    }

    fn start_water_change(&self, plan: WaterChangePlan) -> Result<(), StartError> {
        plan.validate().map_err(StartError::Invalid)?;
        self.start(OperationPlan::water_change(plan))
    }

    fn start_full_drain(&self) -> Result<(), StartError> {
        self.start_full_drain_now()
    }

    fn start_full_fill(&self, force: bool) -> Result<(), StartError> {
        self.start_full_fill_now(force)
    }

    fn clear_drained(&self) -> Result<(), CancelError> {
        {
            let mut state = self.lock();
            self.recover(&mut state);
            if !matches!(state.activity, Activity::Idle) {
                return Err(CancelError::Conflict);
            }
            self.erase_drained_in(&mut state).map_err(|reason| {
                tracing::error!(reason, "the drained state could not be cleared");
                CancelError::NotPersisted(reason)
            })?;
            tracing::info!("the drained state was cleared");
        }

        self.notify.notify_one();

        Ok(())
    }

    fn resume(&self, kind: OperationKind) -> Result<(), StartError> {
        let epoch = self.clock.epoch_seconds();
        {
            let mut state = self.lock();
            if state.flood.latched {
                return Err(StartError::Blocked(Blocker::Leak));
            }
            if state.drained_blocks(kind) {
                return Err(StartError::Blocked(Blocker::SystemDrained));
            }
            let mut operation = match std::mem::replace(&mut state.activity, Activity::Idle) {
                Activity::Suspended(operation) if operation.plan.kind == kind => operation,
                other => {
                    state.activity = other;
                    return Err(StartError::Conflict);
                }
            };

            let ready = if state.supervision == Supervision::Unavailable {
                Err(Blocker::SupervisionUnavailable)
            } else if let Some(blocker) = state
                .floats
                .resume_blocker(operation.plan.kind, operation.phase)
            {
                Err(blocker)
            } else {
                operation.ready_to_resume(state.levels())
            };
            if let Err(blocker) = ready {
                state.activity = Activity::Suspended(operation);
                return Err(StartError::Blocked(blocker));
            }

            let suspended = operation.clone();
            operation.resume();
            if let Err(reason) = self.record_ahead(&mut state, &operation, epoch) {
                tracing::error!(
                    ?kind,
                    reason,
                    "pump operation not resumed, its checkpoint could not be stored"
                );
                state.activity = Activity::Suspended(suspended);
                return Err(StartError::NotPersisted(reason));
            }

            tracing::info!(?kind, "pump operation resumed over the API");
            state.activity = Activity::Running(operation);
            state.fresh_operation = true;
            self.flush_pending(&mut state);
        }

        self.notify.notify_one();

        Ok(())
    }

    fn cancel(&self, kind: OperationKind) -> Result<(), CancelError> {
        let epoch = self.clock.epoch_seconds();

        let outcome = {
            let mut state = self.lock();
            self.recover(&mut state);
            if self.records().get(PumpRecord::Checkpoint) == RecordStatus::Unread {
                return Err(CancelError::NotPersisted(UNREAD));
            }
            let cancelled = match std::mem::replace(&mut state.activity, Activity::Idle) {
                Activity::Running(operation) if operation.plan.kind == kind => {
                    Some((operation, OperationResult::Aborted))
                }
                Activity::Suspended(operation) if operation.plan.kind == kind => {
                    Some((operation, OperationResult::InterruptedByReboot))
                }
                Activity::Resuming(checkpoint) if checkpoint.operation.plan.kind == kind => {
                    Some((checkpoint.operation, OperationResult::InterruptedByReboot))
                }
                other => {
                    state.activity = other;
                    if !state
                        .pending_finish
                        .is_some_and(|finish| finish.kind == kind)
                    {
                        return Ok(());
                    }
                    None
                }
            };

            if let Some((operation, result)) = cancelled {
                self.finish(&mut state, &operation, result, epoch, Instant::now());
                state.last.refill_pending = None;
            }
            self.flush_pending(&mut state);

            if state.invalidation_pending() {
                Err(CancelError::NotPersisted(
                    "the cancel was not recorded and is retried",
                ))
            } else {
                Ok(())
            }
        };

        self.notify.notify_one();
        outcome
    }
}

impl<S: PumpStore, C: Clock> BarrelHoldSource for PumpService<S, C> {
    fn barrel_hold(&self) -> BarrelHold {
        self.lock().barrel_hold()
    }
}

impl<S: PumpStore, C: Clock> PumpStatusSource for PumpService<S, C> {
    fn flood_status(&self) -> FloodStatus {
        self.lock().flood
    }

    fn pump_telemetry(&self) -> PumpsTelemetry {
        let state = self.lock();
        let on =
            |id: PumpId| state.outputs[id.index()].map_or(id.fail_safe_on(), |output| output.on);
        let operation = state.operation_status();

        PumpsTelemetry {
            return_pump: on(PumpId::Return),
            return_confirmed: state.outputs[PumpId::Return.index()]
                .is_some_and(|output| output.on && output.fault.is_none()),
            uv: on(PumpId::Uv),
            makeup: on(PumpId::Makeup),
            drain: on(PumpId::Drain),
            operation_kind: operation.kind,
            operation_state: operation.state,
            circulation_starved: state.circulation_starved,
            level_sensors_suspect: state.level_sensors_suspect,
            return_held_after_drain: state.return_held_after_drain,
            refill_pending: state.last.refill_pending.is_some(),
            invalidation_pending: state.invalidation_pending(),
            supervision: state.supervision,
            system_drained: state.system_drained,
        }
    }

    fn last_top_off(&self) -> Option<OperationRecord> {
        self.lock().last.top_off
    }

    fn float_suspects(&self) -> Vec<WaterLevelRole> {
        self.lock().float_suspects.clone()
    }
}

#[cfg(test)]
mod tests;
