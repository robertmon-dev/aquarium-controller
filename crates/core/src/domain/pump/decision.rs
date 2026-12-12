use serde::{Deserialize, Serialize};

use crate::domain::floats::FloatConditions;
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot, WaterLevelState};

pub const STARVED_LOCKOUTS: usize = 3;
pub const STARVED_WINDOW_S: u64 = 600;
pub const STARVED_CLEAR_S: u64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelConditions {
    pub sump_low: bool,
    pub reservoir_empty: bool,
    pub reservoir_ready: bool,
    pub tank_overflow: bool,
    pub sump_full: bool,
    pub refill_stop_implausible: bool,
    pub sump_high: bool,
    pub high_unconfirmed: bool,
    pub tank_overflow_confirmed: bool,
    pub sump_full_confirmed: bool,
}

const HIGH_WATER: [WaterLevelRole; 3] = [
    WaterLevelRole::MainTank,
    WaterLevelRole::SumpMechanical,
    WaterLevelRole::SumpBiological,
];

impl LevelConditions {
    pub fn from_snapshot(
        snapshot: &WaterLevelSnapshot,
        refill_stop: Option<WaterLevelRole>,
    ) -> Self {
        let snapshot = snapshot.clone().with_plausibility();
        let dangerous = |role: WaterLevelRole, danger: WaterLevelState| {
            let reading = snapshot.get(role);
            reading.faulty || reading.state == danger
        };
        let clean_wet = |role: WaterLevelRole| {
            let reading = snapshot.get(role);
            !reading.faulty && reading.state == WaterLevelState::Wet
        };

        let high = HIGH_WATER.map(|role| snapshot.get(role));
        let high_unconfirmed = high
            .iter()
            .any(|reading| reading.faulty || reading.state == WaterLevelState::Wet)
            && !high
                .iter()
                .any(|reading| !reading.faulty && reading.state == WaterLevelState::Wet);

        Self {
            sump_low: dangerous(WaterLevelRole::SumpPump, WaterLevelState::Dry),
            reservoir_empty: dangerous(WaterLevelRole::SumpReserve, WaterLevelState::Dry),
            reservoir_ready: !dangerous(WaterLevelRole::ReservoirReady, WaterLevelState::Dry),
            tank_overflow: dangerous(WaterLevelRole::MainTank, WaterLevelState::Wet),
            sump_full: refill_stop.is_some_and(|role| dangerous(role, WaterLevelState::Wet)),
            refill_stop_implausible: refill_stop
                .is_some_and(|role| snapshot.get(role).faulty && snapshot.contradicted(role)),
            sump_high: dangerous(WaterLevelRole::SumpMechanical, WaterLevelState::Wet)
                || dangerous(WaterLevelRole::SumpBiological, WaterLevelState::Wet),
            high_unconfirmed,
            tank_overflow_confirmed: clean_wet(WaterLevelRole::MainTank),
            sump_full_confirmed: refill_stop.is_some_and(clean_wet),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Blocker {
    Leak,
    SumpLow,
    ReservoirEmpty,
    TankOverflow,
    LevelsUnavailable,
    ReturnOff,
    SumpFull,
    RecentWaterChange,
    ReservoirLow,
    WaterChange,
    SumpHigh,
    Interlock,
    LevelsUnavailableAfterDrain,
    SupervisionUnavailable,
    StorageUnavailable,
    FloatSumpMin,
    FloatSumpMax,
    FloatReservoirMin,
    FloatsUnavailable,
    SystemDrained,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Supervision {
    Active,
    Unavailable,
    #[default]
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Phase {
    Draining,
    Settling,
    Refilling,
    Emptying,
    BatchPumping,
    BarrelFilling,
}

pub const PHASE_COUNT: usize = 6;

impl Phase {
    pub const fn index(self) -> usize {
        match self {
            Self::Draining => 0,
            Self::Settling => 1,
            Self::Refilling => 2,
            Self::Emptying => 3,
            Self::BatchPumping => 4,
            Self::BarrelFilling => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelDecision {
    pub on: bool,
    pub blocked_by: Option<Blocker>,
}

impl ChannelDecision {
    const fn running(on: bool) -> Self {
        Self {
            on,
            blocked_by: None,
        }
    }

    const fn blocked(blocker: Blocker) -> Self {
        Self {
            on: false,
            blocked_by: Some(blocker),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DecisionInput {
    pub flood_locked: bool,
    pub levels: Option<LevelConditions>,
    pub return_locked_out: bool,
    pub return_forced_off: bool,
    pub uv_forced_off: bool,
    pub phase: Option<Phase>,
    pub return_held_after_drain: bool,
    pub supervision_unavailable: bool,
    pub checkpoint_failed: bool,
    pub drain_history_unknown: bool,
    pub floats: FloatConditions,
    pub system_drained: bool,
    pub drain_allowed_when_drained: bool,
    pub makeup_allowed_when_drained: bool,
    pub return_allowed_when_drained: bool,
}

pub fn decide(input: DecisionInput) -> [ChannelDecision; 4] {
    if input.flood_locked {
        return [ChannelDecision::blocked(Blocker::Leak); 4];
    }
    let return_pump = match input.levels {
        _ if input.system_drained && !input.return_allowed_when_drained => {
            ChannelDecision::blocked(Blocker::SystemDrained)
        }
        _ if input.floats.sump_min => ChannelDecision::blocked(Blocker::FloatSumpMin),
        _ if input.return_held_after_drain => {
            ChannelDecision::blocked(Blocker::LevelsUnavailableAfterDrain)
        }
        None if input.drain_history_unknown => {
            ChannelDecision::blocked(Blocker::StorageUnavailable)
        }
        None if input.return_locked_out => ChannelDecision::blocked(Blocker::SumpLow),
        Some(_)
            if matches!(
                input.phase,
                Some(Phase::Draining | Phase::Settling | Phase::Emptying)
            ) =>
        {
            ChannelDecision::blocked(Blocker::WaterChange)
        }
        Some(levels) if levels.sump_low => ChannelDecision::blocked(Blocker::SumpLow),
        Some(_) if input.return_locked_out => ChannelDecision::blocked(Blocker::SumpLow),
        _ => ChannelDecision::running(!input.return_forced_off),
    };

    let uv = if input.system_drained {
        ChannelDecision::blocked(Blocker::SystemDrained)
    } else if !return_pump.on {
        ChannelDecision::blocked(Blocker::ReturnOff)
    } else {
        ChannelDecision::running(!input.uv_forced_off)
    };

    let refilling = matches!(input.phase, Some(Phase::Refilling | Phase::BatchPumping));
    let makeup = match input.levels {
        _ if input.system_drained && !input.makeup_allowed_when_drained => {
            ChannelDecision::blocked(Blocker::SystemDrained)
        }
        _ if input.floats.sump_max => ChannelDecision::blocked(Blocker::FloatSumpMax),
        _ if input.floats.reservoir_min => ChannelDecision::blocked(Blocker::FloatReservoirMin),
        None => ChannelDecision::blocked(Blocker::LevelsUnavailable),
        Some(_) if refilling && input.checkpoint_failed => {
            ChannelDecision::blocked(Blocker::StorageUnavailable)
        }
        Some(_) if input.supervision_unavailable => {
            ChannelDecision::blocked(Blocker::SupervisionUnavailable)
        }
        Some(levels) if levels.reservoir_empty => ChannelDecision::blocked(Blocker::ReservoirEmpty),
        Some(levels) if levels.tank_overflow => ChannelDecision::blocked(Blocker::TankOverflow),
        Some(levels) if levels.refill_stop_implausible => {
            ChannelDecision::blocked(Blocker::LevelsUnavailable)
        }
        Some(levels) if levels.sump_full => ChannelDecision::blocked(Blocker::SumpFull),
        Some(levels) if levels.sump_high => ChannelDecision::blocked(Blocker::SumpHigh),
        Some(_) if input.return_forced_off => ChannelDecision::blocked(Blocker::ReturnOff),
        Some(_) => ChannelDecision::running(refilling),
    };

    let draining = matches!(input.phase, Some(Phase::Draining | Phase::Emptying));
    let drain = match input.levels {
        _ if input.system_drained && !input.drain_allowed_when_drained => {
            ChannelDecision::blocked(Blocker::SystemDrained)
        }
        _ if input.floats.sump_min => ChannelDecision::blocked(Blocker::FloatSumpMin),
        None => ChannelDecision::blocked(Blocker::LevelsUnavailable),
        Some(_) if draining && input.checkpoint_failed => {
            ChannelDecision::blocked(Blocker::StorageUnavailable)
        }
        Some(_) => ChannelDecision::running(draining),
    };

    [return_pump, uv, makeup, drain]
}

#[cfg(test)]
mod levels_tests;
#[cfg(test)]
mod tests;
