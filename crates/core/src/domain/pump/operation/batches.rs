use super::{
    full_drain_estimate_s, phase_timeout_s, Operation, OperationResult, Step, DOUBT_LIMIT_S,
};
use crate::domain::floats::FloatConditions;
use crate::domain::pump::{LevelConditions, Phase};
use crate::domain::reservoir::BarrelBatch;

pub fn planned_batches(system_volume_l: u32, reservoir_ready_l: u32) -> u32 {
    system_volume_l
        .div_ceil(reservoir_ready_l.max(1))
        .saturating_add(2)
}

pub fn batch_estimate_s(reservoir_ready_l: Option<u32>, makeup_lph: Option<u32>) -> Option<u32> {
    full_drain_estimate_s(reservoir_ready_l, makeup_lph)
}

impl Operation {
    pub const fn fills_system(&self, result: OperationResult) -> bool {
        self.reached_full
            && matches!(
                result,
                OperationResult::Completed | OperationResult::SumpFull | OperationResult::Overflow
            )
    }

    fn pumped_enough(&self) -> bool {
        let batches = u64::from(self.planned_batches.saturating_sub(2));
        let half_the_system_ms = u64::from(self.plan.refill_s) * batches * 500;
        self.ran_ms[Phase::BatchPumping.index()] >= half_the_system_ms
    }

    fn fill_budget_ms(&self) -> u64 {
        let per_batch_s =
            u64::from(phase_timeout_s(self.plan.refill_s)) + u64::from(self.plan.settle_s);
        u64::from(self.planned_batches) * per_batch_s * 1000
    }

    fn enter_batch_phase(&mut self, phase: Phase) -> Step {
        self.phase = phase;
        self.phase_wall_ms = 0;
        self.doubt_ms = 0;
        self.doubted = None;
        self.refill_armed = false;
        Step::PhaseChanged
    }

    pub fn advance_batch(
        &mut self,
        ran_ms: u64,
        wall_ms: u64,
        levels: Option<LevelConditions>,
        floats: FloatConditions,
        barrel: BarrelBatch,
        supervision_unavailable: bool,
    ) -> Step {
        let pumping = self.phase == Phase::BatchPumping;
        self.ran_ms[self.phase.index()] += ran_ms;
        self.refill_wall_ms += wall_ms;
        self.phase_wall_ms += wall_ms;
        if pumping {
            self.refill_armed |= ran_ms > 0;
        }

        if floats.sump_max {
            return Step::Finished(OperationResult::Overflow);
        }

        let filled = levels.is_some_and(|levels| {
            pumping
                && !levels.refill_stop_implausible
                && (levels.tank_overflow_confirmed
                    || (levels.sump_full_confirmed && self.refill_armed))
        });
        let doubted = match levels {
            _ if supervision_unavailable => Some(OperationResult::Aborted),
            None => Some(OperationResult::Aborted),
            Some(levels) if levels.refill_stop_implausible => Some(OperationResult::Aborted),
            Some(_) if filled => None,
            Some(levels) if levels.high_unconfirmed => Some(OperationResult::Overflow),
            Some(levels) if levels.sump_full && !levels.sump_full_confirmed => {
                Some(OperationResult::Aborted)
            }
            Some(levels) if pumping && (levels.reservoir_empty || floats.reservoir_min) => {
                Some(OperationResult::ReservoirEmpty)
            }
            Some(_) => None,
        };
        if self.doubted != doubted {
            self.doubted = doubted;
            self.doubt_ms = 0;
        }
        match doubted {
            Some(OperationResult::ReservoirEmpty) => {
                self.doubt_ms += wall_ms;
                if self.doubt_ms >= u64::from(DOUBT_LIMIT_S) * 1000 {
                    if self.batch >= self.planned_batches {
                        return Step::Finished(OperationResult::RefillTimeout);
                    }
                    return self.enter_batch_phase(Phase::BarrelFilling);
                }
            }
            Some(result) => return self.doubt(wall_ms, result),
            None => {}
        }

        if let Some(levels) = levels {
            if filled {
                if !self.pumped_enough() {
                    return Step::Finished(OperationResult::Incomplete);
                }
                self.reached_full = true;
                return Step::Finished(if levels.tank_overflow_confirmed {
                    OperationResult::Overflow
                } else {
                    OperationResult::SumpFull
                });
            }
            if levels.sump_high || levels.tank_overflow_confirmed {
                return Step::Finished(OperationResult::Overflow);
            }
        }

        if !pumping {
            let reservoir_ready = levels.is_some_and(|levels| levels.reservoir_ready);
            match barrel {
                BarrelBatch::Failed => return Step::Finished(OperationResult::Aborted),
                BarrelBatch::Ready if reservoir_ready => {
                    if self.batch >= self.planned_batches {
                        return Step::Finished(OperationResult::RefillTimeout);
                    }
                    self.batch += 1;
                    return self.enter_batch_phase(Phase::BatchPumping);
                }
                BarrelBatch::Ready | BarrelBatch::Waiting => {}
            }
        }

        let phase_limit_s = if pumping {
            phase_timeout_s(self.plan.refill_s)
        } else {
            self.plan.settle_s
        };
        if self.phase_wall_ms > u64::from(phase_limit_s) * 1000
            || self.refill_wall_ms > self.fill_budget_ms()
        {
            Step::Finished(OperationResult::RefillTimeout)
        } else {
            Step::Continue
        }
    }
}
