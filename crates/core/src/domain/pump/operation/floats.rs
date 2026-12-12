use super::{full_drain_timeout_s, Operation, OperationResult, Step};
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
}
