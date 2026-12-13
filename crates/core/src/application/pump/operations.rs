use tokio::time::Instant;

use super::service::PumpService;
use super::state::{Activity, FinishWrite, LevelInput, PendingFinish, State};
use crate::application::stored_record::RecordStatus;
use crate::domain::cron::CivilTime;
use crate::domain::pump::{
    full_drain_estimate_s, litres, Blocker, LevelConditions, Operation, OperationEvent,
    OperationKind, OperationPlan, OperationResult, SkipReason, SkippedWindow,
};
use crate::ports::inbound::StartError;
use crate::ports::outbound::{Clock, PumpRecord, PumpStore};

const fn kind_slot(kind: OperationKind) -> Option<usize> {
    match kind {
        OperationKind::TopOff => Some(0),
        OperationKind::WaterChange => Some(1),
        OperationKind::FullDrain | OperationKind::FullFill => None,
    }
}

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub fn fire_due_windows(&self, levels: Option<LevelConditions>) -> bool {
        let (started, _) = self.fire_due_windows_deferred(
            &mut self.lock(),
            LevelInput::Conditions(levels),
            Instant::now(),
        );
        self.persist_pending();
        started
    }

    pub(super) fn fire_due_windows_deferred(
        &self,
        state: &mut State,
        input: LevelInput,
        now: Instant,
    ) -> (bool, Option<LevelConditions>) {
        let clock = self
            .clock
            .epoch_seconds()
            .zip(self.clock.local_civil_time());
        let due = clock.filter(|(epoch, _)| state.last_fired_minute != Some(epoch / 60));

        if let Some((epoch, _)) = due {
            state.last_fired_minute = Some(epoch / 60);
            self.recover(state);
        }
        state.level_input = input;
        let levels = state.levels();
        let started = due.is_some_and(|(epoch, civil)| self.fire_windows(state, epoch, civil, now));
        (started, levels)
    }

    fn fire_windows(&self, state: &mut State, epoch: u64, civil: CivilTime, now: Instant) -> bool {
        let minute = epoch / 60;
        let mut due: Vec<(OperationKind, usize, OperationPlan)> = Vec::new();

        for (index, window) in state.schedule.water_change.iter_mut().enumerate() {
            if window.due(civil, epoch) {
                due.push((
                    OperationKind::WaterChange,
                    index,
                    OperationPlan::water_change(window.plan),
                ));
            }
        }

        for (index, window) in state.schedule.top_off.iter_mut().enumerate() {
            if window.due(civil, epoch) {
                due.push((
                    OperationKind::TopOff,
                    index,
                    OperationPlan::top_off(window.plan),
                ));
            }
        }

        due.retain(|(kind, _, _)| {
            kind_slot(*kind)
                .and_then(|slot| state.started_before_boot[slot])
                .is_none_or(|started| started / 60 != minute)
        });

        let mut started = false;

        for (kind, index, plan) in due {
            match self.begin(state, plan, now, Some(epoch)) {
                Ok(()) => started = true,
                Err(error) => {
                    let (reason, blocked_by) = match error {
                        StartError::Blocked(blocker) => (SkipReason::Blocked, Some(blocker)),
                        StartError::NotPersisted(_) => (SkipReason::Storage, None),
                        _ => (SkipReason::Busy, None),
                    };

                    tracing::warn!(
                        ?kind,
                        index,
                        ?reason,
                        ?blocked_by,
                        "scheduled pump window skipped"
                    );

                    state.last_skipped = Some(SkippedWindow {
                        kind,
                        index: index as u8,
                        reason,
                        blocked_by,
                        at: Some(epoch),
                    });
                }
            }
        }

        started
    }

    pub(super) fn start(&self, plan: OperationPlan) -> Result<(), StartError> {
        let epoch = self.clock.epoch_seconds();
        {
            let mut state = self.lock();
            self.recover(&mut state);

            if plan.kind == OperationKind::WaterChange
                && !state.settings.drain_fits_reservoir(plan.drain_s)
            {
                return Err(StartError::Invalid(
                    "the planned drain exceeds the water the reservoir holds",
                ));
            }

            if plan.kind == OperationKind::WaterChange
                && !state.settings.drain_fits_sump(plan.drain_s)
            {
                return Err(StartError::Invalid(
                    "the planned drain exceeds the sump buffer",
                ));
            }

            self.begin(&mut state, plan, Instant::now(), epoch)?;
            self.flush_pending(&mut state);
        }
        self.notify.notify_one();
        Ok(())
    }

    pub(super) fn start_full_drain_now(&self) -> Result<(), StartError> {
        let epoch = self.clock.epoch_seconds();
        {
            let mut state = self.lock();
            let estimate_s = full_drain_estimate_s(
                state.settings.system_volume_l,
                state.settings.flow_lph.drain,
            )
            .ok_or(StartError::Invalid(
                "a full drain needs system_volume_l and flow_lph.drain",
            ))?;
            let plan = OperationPlan::full_drain_for(estimate_s);
            self.recover(&mut state);

            let now = Instant::now();
            self.records_allow(plan.kind)?;
            state.admit(&plan, now, epoch)?;

            if let Err(reason) = self.mark_drained(&mut state) {
                tracing::error!(
                    reason,
                    "full drain not started, the drained flag could not be stored"
                );
                return Err(StartError::NotPersisted(reason));
            }

            self.begin(&mut state, plan, now, epoch)?;
            self.flush_pending(&mut state);
        }
        self.notify.notify_one();
        Ok(())
    }

    pub(super) fn begin(
        &self,
        state: &mut State,
        plan: OperationPlan,
        now: Instant,
        epoch: Option<u64>,
    ) -> Result<(), StartError> {
        self.begin_operation(state, Operation::start(plan, epoch), now, epoch)
    }

    pub(super) fn begin_operation(
        &self,
        state: &mut State,
        operation: Operation,
        now: Instant,
        epoch: Option<u64>,
    ) -> Result<(), StartError> {
        let plan = operation.plan;
        self.records_allow(plan.kind)?;
        state.admit(&plan, now, epoch)?;

        if let Err(reason) = self.record_ahead(state, &operation, epoch) {
            tracing::error!(kind = ?plan.kind, reason, "pump operation not started, its checkpoint could not be stored");
            return Err(StartError::NotPersisted(reason));
        }

        if let Activity::Running(preempted) = std::mem::replace(&mut state.activity, Activity::Idle)
        {
            self.finish(state, &preempted, OperationResult::Aborted, epoch, now);
            state.pending_finish = None;
            state.pending.last = true;
        }

        state.activity = Activity::Running(operation);
        state.fresh_operation = true;
        tracing::info!(kind = ?plan.kind, "pump operation started");

        Ok(())
    }

    fn records_allow(&self, kind: OperationKind) -> Result<(), StartError> {
        let records = self.records();
        let unread = |record| records.get(record) == RecordStatus::Unread;

        if unread(PumpRecord::Checkpoint)
            || (kind != OperationKind::TopOff && unread(PumpRecord::LastOperations))
        {
            return Err(StartError::Blocked(Blocker::StorageUnavailable));
        }
        Ok(())
    }

    pub(super) fn finish(
        &self,
        state: &mut State,
        operation: &Operation,
        result: OperationResult,
        epoch: Option<u64>,
        now: Instant,
    ) {
        let sump_low =
            state.floats.sump_min || state.levels().is_some_and(|levels| levels.sump_low);
        let mut record = operation
            .record(result)
            .graded(state.settings.flow_lph, sump_low);
        record.finished_at = epoch;
        let result = record.result;

        state.last.remember(operation, record);

        if record.kind == OperationKind::WaterChange {
            state.water_change_ended = Some((now, result));
        }
        if record.kind == OperationKind::FullFill && operation.fills_system(result) {
            self.release_drained(state);
        }

        state.activity = Activity::Idle;
        state.pending.last = false;
        state.pending_finish = Some(PendingFinish {
            kind: record.kind,
            next: FinishWrite::MarkFinished,
            reported: false,
        });

        tracing::info!(kind = ?record.kind, ?result, "pump operation finished");

        let flows = state.settings.flow_lph;
        state.pending.events.push(OperationEvent {
            record,
            finished_at: epoch,
            drained_l: litres(record.drain_ran_s, flows.drain),
            refilled_l: litres(record.refill_ran_s, flows.makeup),
        });
    }
}

#[cfg(test)]
mod full_drain_tests;
#[cfg(test)]
mod gap_tests;
#[cfg(test)]
mod tests;
