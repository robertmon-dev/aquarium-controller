use serde::{Deserialize, Serialize};

use super::decision::{Blocker, LevelConditions, Phase, PHASE_COUNT};
use super::settings::{FlowRates, WaterChangePlan, MAX_TOP_OFF_S};

pub const REFILL_TIMEOUT_GRACE_S: u32 = 300;
pub const MIN_REFILL_SHARE_PCT: u64 = 70;
pub const DOUBT_LIMIT_S: u32 = 30;
pub const DRAIN_EMPTIED_S: u32 = 900;
pub const DRAIN_RESUME_S: u32 = 120;
pub const DRAIN_PAUSE_LIMIT_S: u32 = 4 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum OperationKind {
    TopOff,
    WaterChange,
    FullDrain,
    FullFill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationPlan {
    pub kind: OperationKind,
    pub drain_s: u32,
    pub settle_s: u32,
    pub refill_s: u32,

    #[serde(default)]
    pub follow_up: bool,
}

impl OperationPlan {
    pub const fn top_off(duration_s: u32) -> Self {
        Self {
            kind: OperationKind::TopOff,
            drain_s: 0,
            settle_s: 0,
            refill_s: duration_s,
            follow_up: false,
        }
    }

    pub const fn follow_up(duration_s: u32) -> Self {
        Self {
            follow_up: true,
            ..Self::top_off(duration_s)
        }
    }

    pub const fn full_drain() -> Self {
        Self {
            kind: OperationKind::FullDrain,
            drain_s: 0,
            settle_s: 0,
            refill_s: 0,
            follow_up: false,
        }
    }

    pub const fn full_drain_for(estimate_s: u32) -> Self {
        Self {
            drain_s: estimate_s,
            ..Self::full_drain()
        }
    }

    pub const fn full_fill() -> Self {
        Self {
            kind: OperationKind::FullFill,
            ..Self::full_drain()
        }
    }

    pub const fn full_fill_for(batch_s: u32, barrel_ceiling_s: u32) -> Self {
        Self {
            settle_s: barrel_ceiling_s,
            refill_s: batch_s,
            ..Self::full_fill()
        }
    }

    pub const fn water_change(plan: WaterChangePlan) -> Self {
        Self {
            kind: OperationKind::WaterChange,
            drain_s: plan.drain_s,
            settle_s: plan.settle_s,
            refill_s: plan.refill_s,
            follow_up: false,
        }
    }

    const fn target_s(&self, phase: Phase) -> u32 {
        match phase {
            Phase::Draining => self.drain_s,
            Phase::Settling => self.settle_s,
            Phase::Refilling => self.refill_s,
            Phase::Emptying | Phase::BatchPumping | Phase::BarrelFilling => 0,
        }
    }

    const fn first_phase(&self) -> Phase {
        match self.kind {
            OperationKind::TopOff => Phase::Refilling,
            OperationKind::WaterChange => Phase::Draining,
            OperationKind::FullDrain => Phase::Emptying,
            OperationKind::FullFill => Phase::BatchPumping,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum OperationResult {
    Completed,
    Overflow,
    SumpFull,
    ReservoirEmpty,
    Aborted,
    InterruptedByReboot,
    RefillTimeout,
    Incomplete,
    DrainTimeout,
    Emptied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct OperationRecord {
    pub kind: OperationKind,

    #[cfg_attr(feature = "ts-export", ts(type = "number | null"))]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub started_at: Option<u64>,

    pub drain_ran_s: u32,
    pub settle_ran_s: u32,
    pub refill_ran_s: u32,
    pub result: OperationResult,
    pub resumed: bool,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable, as = "Option<f64>"))]
    pub finished_at: Option<u64>,

    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub follow_up: bool,
}

impl OperationRecord {
    pub fn graded(mut self, flows: FlowRates, sump_low: bool) -> Self {
        let refill_ended = matches!(
            self.result,
            OperationResult::Completed | OperationResult::SumpFull | OperationResult::Overflow
        );
        if self.kind != OperationKind::WaterChange || !refill_ended {
            return self;
        }

        let short = match (flows.drain, flows.makeup) {
            (Some(drain), Some(makeup)) => {
                u64::from(self.refill_ran_s) * u64::from(makeup) * 100
                    < MIN_REFILL_SHARE_PCT * u64::from(self.drain_ran_s) * u64::from(drain)
            }
            _ => self.refill_ran_s == 0 && self.drain_ran_s > 0,
        };
        let dry = sump_low && self.result != OperationResult::Overflow;

        if short || dry {
            self.result = OperationResult::Incomplete;
        }

        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Continue,
    PhaseChanged,
    Finished(OperationResult),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    pub plan: OperationPlan,
    pub phase: Phase,
    #[serde(deserialize_with = "ran_ms_padded")]
    pub ran_ms: [u64; PHASE_COUNT],
    pub started_at: Option<u64>,
    pub resumed: bool,

    #[serde(default)]
    pub refill_wall_ms: u64,

    #[serde(default)]
    pub drain_switched: bool,

    #[serde(default)]
    pub drain_wall_ms: u64,

    #[serde(default)]
    pub batch: u32,

    #[serde(default)]
    pub planned_batches: u32,

    #[serde(default)]
    pub phase_wall_ms: u64,

    #[serde(skip)]
    pub refill_armed: bool,

    #[serde(skip)]
    pub doubt_ms: u64,

    #[serde(skip)]
    pub doubted: Option<OperationResult>,

    #[serde(skip)]
    pub reached_full: bool,
}

fn ran_ms_padded<'de, D>(deserializer: D) -> Result<[u64; PHASE_COUNT], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let stored = Vec::<u64>::deserialize(deserializer)?;
    if stored.len() > PHASE_COUNT {
        return Err(serde::de::Error::invalid_length(
            stored.len(),
            &"at most six phase counters",
        ));
    }
    let mut ran_ms = [0; PHASE_COUNT];
    ran_ms[..stored.len()].copy_from_slice(&stored);
    Ok(ran_ms)
}

pub fn full_drain_estimate_s(volume_l: Option<u32>, drain_lph: Option<u32>) -> Option<u32> {
    let volume = u64::from(volume_l?);
    let flow = u64::from(drain_lph.filter(|&flow| flow > 0)?);
    Some(u32::try_from((volume * 3600).div_ceil(flow)).unwrap_or(u32::MAX))
}

pub const fn full_drain_timeout_s(estimate_s: u32) -> u32 {
    let scaled = (estimate_s as u64 * 3).div_ceil(2);
    if scaled > u32::MAX as u64 {
        u32::MAX
    } else {
        scaled as u32
    }
}

pub const fn refill_timeout_s(refill_s: u32) -> u32 {
    phase_timeout_s(refill_s)
}

pub const fn phase_timeout_s(target_s: u32) -> u32 {
    let doubled = target_s.saturating_mul(2);
    let graced = target_s.saturating_add(REFILL_TIMEOUT_GRACE_S);

    if doubled > graced {
        doubled
    } else {
        graced
    }
}

impl Operation {
    pub const fn start(plan: OperationPlan, started_at: Option<u64>) -> Self {
        Self {
            phase: plan.first_phase(),
            plan,
            ran_ms: [0; PHASE_COUNT],
            started_at,
            resumed: false,
            refill_wall_ms: 0,
            drain_switched: false,
            drain_wall_ms: 0,
            batch: 0,
            planned_batches: 0,
            phase_wall_ms: 0,
            refill_armed: false,
            doubt_ms: 0,
            doubted: None,
            reached_full: false,
        }
    }

    pub fn start_full_fill(
        plan: OperationPlan,
        started_at: Option<u64>,
        planned_batches: u32,
    ) -> Self {
        let mut operation = Self::start(plan, started_at);
        operation.batch = 1;
        operation.planned_batches = planned_batches;
        operation
    }

    pub fn drained(&self) -> bool {
        self.drain_switched || self.ran_ms[Phase::Draining.index()] > 0
    }

    pub const fn ran_s(&self, phase: Phase) -> u32 {
        (self.ran_ms[phase.index()] / 1000) as u32
    }

    pub const fn drain_ran_s(&self) -> u32 {
        ((self.ran_ms[Phase::Draining.index()] + self.ran_ms[Phase::Emptying.index()]) / 1000)
            as u32
    }

    pub const fn refill_ran_s(&self) -> u32 {
        ((self.ran_ms[Phase::Refilling.index()] + self.ran_ms[Phase::BatchPumping.index()]) / 1000)
            as u32
    }

    pub fn remaining_s(&self) -> u32 {
        let target_ms = u64::from(self.plan.target_s(self.phase)) * 1000;
        target_ms
            .saturating_sub(self.ran_ms[self.phase.index()])
            .div_ceil(1000) as u32
    }

    pub fn advance(&mut self, ran_ms: u64, wall_ms: u64, levels: Option<LevelConditions>) -> Step {
        let slot = self.phase.index();
        let Some(levels) = levels else {
            match self.phase {
                Phase::Draining => self.drain_wall_ms += wall_ms,
                Phase::Refilling => self.refill_wall_ms += wall_ms,
                Phase::Settling | Phase::Emptying | Phase::BatchPumping | Phase::BarrelFilling => {}
            }
            if self.phase != Phase::Settling {
                self.ran_ms[slot] += ran_ms;
            }
            return self.doubt(wall_ms, OperationResult::Aborted);
        };

        self.ran_ms[slot] += ran_ms;
        let done = self.ran_ms[slot] >= u64::from(self.plan.target_s(self.phase)) * 1000;

        match self.phase {
            Phase::Draining => self.drain_wall_ms += wall_ms,
            Phase::Refilling => {
                self.refill_wall_ms += wall_ms;
                self.refill_armed |= ran_ms > 0;
            }
            Phase::Settling | Phase::Emptying | Phase::BatchPumping | Phase::BarrelFilling => {}
        }

        let timed_out =
            self.refill_wall_ms > u64::from(refill_timeout_s(self.plan.refill_s)) * 1000;
        let drain_timed_out =
            self.drain_wall_ms > u64::from(phase_timeout_s(self.plan.drain_s)) * 1000;

        let doubted = match self.phase {
            Phase::Refilling if levels.reservoir_empty => Some(OperationResult::ReservoirEmpty),
            Phase::Refilling if levels.tank_overflow && !levels.high_unconfirmed => None,
            Phase::Refilling if levels.refill_stop_implausible => Some(OperationResult::Aborted),
            Phase::Refilling if levels.sump_full && self.refill_may_end() => None,
            Phase::Refilling if levels.high_unconfirmed => Some(OperationResult::Overflow),
            _ => None,
        };
        if let Some(result) = doubted {
            return self.doubt(wall_ms, result);
        }
        self.doubt_ms = 0;

        match self.phase {
            Phase::Draining if done => {
                self.phase = Phase::Settling;
                Step::PhaseChanged
            }
            Phase::Draining if drain_timed_out => Step::Finished(OperationResult::DrainTimeout),
            Phase::Settling if done => {
                self.phase = Phase::Refilling;
                self.refill_wall_ms = 0;
                self.refill_armed = false;
                Step::PhaseChanged
            }
            Phase::Refilling if levels.tank_overflow => Step::Finished(OperationResult::Overflow),
            Phase::Refilling if levels.sump_full && self.refill_may_end() => {
                Step::Finished(OperationResult::SumpFull)
            }
            Phase::Refilling if levels.sump_high => Step::Finished(OperationResult::Overflow),
            Phase::Refilling if done => Step::Finished(OperationResult::Completed),
            Phase::Refilling if timed_out => Step::Finished(OperationResult::RefillTimeout),
            _ => Step::Continue,
        }
    }

    fn refill_may_end(&self) -> bool {
        self.plan.kind == OperationKind::TopOff || self.refill_armed
    }

    fn doubt(&mut self, wall_ms: u64, result: OperationResult) -> Step {
        self.doubt_ms += wall_ms;
        if self.doubt_ms >= u64::from(DOUBT_LIMIT_S) * 1000 {
            Step::Finished(result)
        } else {
            Step::Continue
        }
    }

    pub(crate) fn wait_for_drain_off(&mut self, elapsed_ms: u64, drain_on: bool) -> Step {
        self.doubt_ms = 0;
        if self.plan.kind != OperationKind::FullDrain {
            self.ran_ms[Phase::Settling.index()] = 0;
        }
        if drain_on {
            self.ran_ms[Phase::Draining.index()] += elapsed_ms;
        }
        self.drain_wall_ms += elapsed_ms;
        if self.drain_wall_ms > u64::from(phase_timeout_s(self.plan.drain_s)) * 1000 {
            Step::Finished(OperationResult::DrainTimeout)
        } else {
            Step::Continue
        }
    }

    pub fn resume(&mut self) {
        if self.phase == Phase::Settling {
            self.ran_ms[Phase::Settling.index()] = 0;
            self.doubt_ms = 0;
        }

        self.resumed = true;
        self.refill_armed = false;
    }

    pub fn ready_to_resume(&self, levels: Option<LevelConditions>) -> Result<(), Blocker> {
        let levels = levels.ok_or(Blocker::LevelsUnavailable)?;

        if levels.refill_stop_implausible {
            return Err(Blocker::LevelsUnavailable);
        }

        if self.phase == Phase::Refilling && levels.reservoir_empty {
            return Err(Blocker::ReservoirEmpty);
        }

        if self.phase != Phase::Settling {
            if levels.tank_overflow {
                return Err(Blocker::TankOverflow);
            }
            if levels.sump_high {
                return Err(Blocker::SumpHigh);
            }
        }

        Ok(())
    }

    pub const fn record(&self, result: OperationResult) -> OperationRecord {
        OperationRecord {
            kind: self.plan.kind,
            started_at: self.started_at,
            drain_ran_s: self.drain_ran_s(),
            settle_ran_s: self.ran_s(Phase::Settling),
            refill_ran_s: self.refill_ran_s(),
            result,
            resumed: self.resumed,
            finished_at: None,
            follow_up: self.plan.follow_up,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub operation: Operation,
    pub checkpoint_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeVerdict {
    Resume,
    Wait,
    Suspend,
}

pub fn resume_verdict(
    checkpoint_at: Option<u64>,
    now_epoch: Option<u64>,
    uptime_s: u64,
    window_s: u32,
    ready: bool,
) -> ResumeVerdict {
    let window = u64::from(window_s);
    let waited_too_long = uptime_s >= window;

    let Some(saved) = checkpoint_at.filter(|_| window > 0) else {
        return ResumeVerdict::Suspend;
    };

    let Some(now) = now_epoch else {
        return if waited_too_long {
            ResumeVerdict::Suspend
        } else {
            ResumeVerdict::Wait
        };
    };

    if now < saved || now - saved >= window {
        return ResumeVerdict::Suspend;
    }

    match (ready, waited_too_long) {
        (true, _) => ResumeVerdict::Resume,
        (false, true) => ResumeVerdict::Suspend,
        (false, false) => ResumeVerdict::Wait,
    }
}

pub fn litres(ran_s: u32, flow_lph: Option<u32>) -> Option<f32> {
    flow_lph.map(|flow| ran_s as f32 * flow as f32 / 3600.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OperationEvent {
    pub record: OperationRecord,
    pub finished_at: Option<u64>,
    pub drained_l: Option<f32>,
    pub refilled_l: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StoredOverride {
    #[serde(deserialize_with = "Option::deserialize")]
    pub expires_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RuntimeCounters {
    pub runtime_s: [u64; 4],
    pub reset_at: [Option<u64>; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LastOperations {
    pub top_off: Option<OperationRecord>,
    pub water_change: Option<OperationRecord>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_drain: Option<OperationRecord>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_fill: Option<OperationRecord>,

    #[serde(default)]
    pub drained_at: Option<u64>,

    #[serde(default)]
    pub refill_pending: Option<u32>,
}

impl LastOperations {
    pub fn remember(&mut self, operation: &Operation, record: OperationRecord) {
        match record.kind {
            OperationKind::TopOff => {
                let added = record.refill_ran_s > 0
                    || matches!(
                        record.result,
                        OperationResult::SumpFull | OperationResult::Overflow
                    );
                if added {
                    self.refill_pending = None;
                }
                self.top_off = Some(record);
            }
            OperationKind::FullDrain => self.full_drain = Some(record),
            OperationKind::FullFill => self.full_fill = Some(record),
            OperationKind::WaterChange => {
                if operation.drained() {
                    self.drained_at = record.started_at;
                }
                match record.result {
                    OperationResult::Completed
                    | OperationResult::SumpFull
                    | OperationResult::Overflow => self.refill_pending = None,
                    OperationResult::Aborted
                    | OperationResult::ReservoirEmpty
                    | OperationResult::Incomplete
                    | OperationResult::RefillTimeout
                        if record.drain_ran_s > 0 =>
                    {
                        let missing = operation.plan.refill_s.saturating_sub(record.refill_ran_s);
                        let owed = if missing == 0 {
                            operation.plan.refill_s
                        } else {
                            missing
                        };
                        self.refill_pending = Some(owed.clamp(1, MAX_TOP_OFF_S));
                    }
                    _ => {}
                }
                self.water_change = Some(record);
            }
        }
    }

    pub fn last_drain_started_at(&self) -> Option<u64> {
        self.drained_at.or_else(|| {
            self.water_change
                .filter(|record| record.drain_ran_s > 0)
                .and_then(|record| record.started_at)
        })
    }
}

mod batches;
mod floats;

pub use batches::{batch_estimate_s, planned_batches};
#[cfg(test)]
mod record_tests;
#[cfg(test)]
mod tests;
