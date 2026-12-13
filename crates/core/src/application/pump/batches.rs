use tokio::time::Instant;

use super::service::PumpService;
use super::state::State;
use super::PumpTiming;
use crate::domain::pump::{batch_estimate_s, planned_batches, Operation, OperationPlan};
use crate::ports::inbound::StartError;
use crate::ports::outbound::{Clock, PumpStore};

fn fill_allowed(state: &State, force: bool) -> Result<(), StartError> {
    if state.system_drained {
        return Ok(());
    }
    if !force {
        return Err(StartError::Invalid(
            "a full fill needs the drained state, or force while the sump is low",
        ));
    }
    let sump_low = state.floats.sump_min || state.levels().is_some_and(|levels| levels.sump_low);
    if sump_low {
        Ok(())
    } else {
        Err(StartError::Invalid(
            "a forced full fill needs the sump below its operating level",
        ))
    }
}

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub(super) fn start_full_fill_now(&self, force: bool) -> Result<(), StartError> {
        let epoch = self.clock.epoch_seconds();
        {
            let mut state = self.lock();
            let settings = &state.settings;
            let (Some(volume), Some(reservoir), Some(batch_s)) = (
                settings.system_volume_l,
                settings.reservoir_ready_l,
                batch_estimate_s(settings.reservoir_ready_l, settings.flow_lph.makeup),
            ) else {
                return Err(StartError::Invalid(
                    "a full fill needs system_volume_l, reservoir_ready_l and flow_lph.makeup",
                ));
            };
            let ceiling_s = PumpTiming::BARREL_PHASE_CEILING.as_secs() as u32;
            let operation = Operation::start_full_fill(
                OperationPlan::full_fill_for(batch_s, ceiling_s),
                epoch,
                planned_batches(volume, reservoir),
            );
            self.recover(&mut state);

            let now = Instant::now();
            state.admit(&operation.plan, now, epoch)?;
            fill_allowed(&state, force)?;
            if !state.system_drained {
                if let Err(reason) = self.mark_drained(&mut state) {
                    tracing::error!(
                        reason,
                        "full fill not started, the drained flag could not be stored"
                    );
                    return Err(StartError::NotPersisted(reason));
                }
            }
            self.begin_operation(&mut state, operation, now, epoch)?;
            self.flush_pending(&mut state);
        }
        self.notify.notify_one();
        Ok(())
    }

    pub(super) fn release_drained(&self, state: &mut State) {
        if !state.system_drained {
            return;
        }
        match self.erase_drained_in(state) {
            Ok(()) => tracing::info!("the full fill completed, the drained state is cleared"),
            Err(reason) => tracing::error!(
                reason,
                "the full fill completed but the drained state could not be cleared"
            ),
        }
    }
}

#[cfg(test)]
mod tests;
