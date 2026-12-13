use super::{
    full_drain_timeout_s, Operation, OperationKind, OperationResult, Step, DOUBT_LIMIT_S,
    DRAIN_EMPTIED_S, DRAIN_PAUSE_LIMIT_S, DRAIN_RESUME_S,
};
use crate::domain::floats::FloatConditions;
use crate::domain::pump::{LevelConditions, Phase};

impl Operation {
    pub fn advance_floats(
        &mut self,
        ran_ms: u64,
        wall_ms: u64,
        levels: Option<LevelConditions>,
        floats: FloatConditions,
    ) -> Step {
        match self.phase {
            Phase::Settling if self.plan.kind == OperationKind::FullDrain => {
                self.advance_pause(wall_ms, levels, floats)
            }
            Phase::Emptying => self.advance_emptying(ran_ms, wall_ms, levels, floats),
            Phase::Draining if floats.sump_min => {
                self.drain_wall_ms += wall_ms;
                self.doubt(wall_ms, OperationResult::Aborted)
            }
            Phase::Refilling if floats.sump_max => {
                self.ran_ms[Phase::Refilling.index()] += ran_ms;
                self.refill_wall_ms += wall_ms;
                Step::Finished(OperationResult::Overflow)
            }
            phase => {
                let empty = floats.reservoir_min && phase == Phase::Refilling;
                let levels = levels.map(|mut levels| {
                    levels.reservoir_empty |= empty;
                    levels
                });
                self.advance(ran_ms, wall_ms, levels)
            }
        }
    }

    fn advance_emptying(
        &mut self,
        ran_ms: u64,
        wall_ms: u64,
        levels: Option<LevelConditions>,
        floats: FloatConditions,
    ) -> Step {
        self.ran_ms[Phase::Emptying.index()] += ran_ms;
        self.drain_wall_ms += wall_ms;

        let doubted = match levels {
            _ if floats.sump_min => Some(OperationResult::Emptied),
            Some(levels) if levels.sump_low => Some(OperationResult::Emptied),
            None => Some(OperationResult::Aborted),
            Some(_) => None,
        };
        if self.doubted != doubted {
            self.doubted = doubted;
            self.doubt_ms = 0;
        }
        let step = match doubted {
            Some(OperationResult::Emptied) => {
                self.doubt_ms += wall_ms;
                if self.doubt_ms >= u64::from(DOUBT_LIMIT_S) * 1000 {
                    return self.switch_drain(Phase::Settling);
                }
                Step::Continue
            }
            Some(result) => self.doubt(wall_ms, result),
            None => Step::Continue,
        };
        if step != Step::Continue {
            return step;
        }

        let timeout_ms = u64::from(full_drain_timeout_s(self.plan.drain_s)) * 1000;
        if self.drain_wall_ms > timeout_ms {
            Step::Finished(OperationResult::DrainTimeout)
        } else {
            Step::Continue
        }
    }

    fn advance_pause(
        &mut self,
        wall_ms: u64,
        levels: Option<LevelConditions>,
        floats: FloatConditions,
    ) -> Step {
        let slot = Phase::Settling.index();
        self.ran_ms[slot] += wall_ms;

        let seen = match levels {
            _ if floats.sump_min => Some(OperationResult::Emptied),
            Some(levels) if levels.sump_low => Some(OperationResult::Emptied),
            None => Some(OperationResult::Aborted),
            Some(_) => None,
        };
        if self.doubted != seen {
            self.doubted = seen;
            self.doubt_ms = 0;
        }
        if seen == Some(OperationResult::Aborted) {
            return self.doubt(wall_ms, OperationResult::Aborted);
        }
        self.doubt_ms += wall_ms;

        let high = floats.sump_max || levels.is_some_and(|levels| levels.sump_high);
        let limit_s = if seen.is_some() {
            DRAIN_EMPTIED_S
        } else {
            DRAIN_RESUME_S
        };
        let held = self.doubt_ms >= u64::from(limit_s) * 1000;

        if seen.is_some() && held {
            Step::Finished(OperationResult::Emptied)
        } else if seen.is_none() && (held || high) {
            self.switch_drain(Phase::Emptying)
        } else if self.ran_ms[slot] > u64::from(DRAIN_PAUSE_LIMIT_S) * 1000 {
            Step::Finished(OperationResult::DrainTimeout)
        } else {
            Step::Continue
        }
    }

    fn switch_drain(&mut self, next: Phase) -> Step {
        self.phase = next;
        self.doubted = None;
        self.doubt_ms = 0;
        Step::PhaseChanged
    }
}
