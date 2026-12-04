use super::{Operation, OperationResult, Step};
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
}
