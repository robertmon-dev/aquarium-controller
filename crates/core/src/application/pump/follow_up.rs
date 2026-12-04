use core::time::Duration;

use tokio::time::Instant;

use super::service::PumpService;
use super::state::State;
use crate::domain::pump::{Blocker, OperationPlan};
use crate::ports::inbound::StartError;
use crate::ports::outbound::{Clock, PumpStore};

const FOLLOW_UP_HEALTHY: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(super) struct FollowUpWatch {
    healthy_for: Duration,
}

impl FollowUpWatch {
    pub(super) fn due(&mut self, ready: bool, elapsed: Duration) -> bool {
        if !ready {
            self.healthy_for = Duration::ZERO;
            return false;
        }
        self.healthy_for = self.healthy_for.saturating_add(elapsed);
        if self.healthy_for < FOLLOW_UP_HEALTHY {
            return false;
        }
        self.healthy_for = Duration::ZERO;
        true
    }
}

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub(super) fn start_follow_up(&self, state: &mut State, now: Instant) -> bool {
        let Some(duration_s) = state.last.refill_pending else {
            return false;
        };
        let Some(epoch) = self.clock.epoch_seconds() else {
            return false;
        };
        match self.begin(
            state,
            OperationPlan::follow_up(duration_s),
            now,
            Some(epoch),
        ) {
            Ok(()) => {
                tracing::info!(duration_s, "follow-up top-off after a failed water change");
                state.last.refill_pending = None;
                state.pending.last = true;
                true
            }
            Err(StartError::Blocked(Blocker::SumpFull | Blocker::FloatSumpMax)) => {
                tracing::info!("the sump is already full, no follow-up top-off needed");
                state.last.refill_pending = None;
                state.pending.last = true;
                false
            }
            Err(error) => {
                tracing::debug!(?error, "follow-up top-off waits");
                false
            }
        }
    }
}
