use core::time::Duration;

use serde::{Deserialize, Serialize};

use crate::domain::pump::{Blocker, OperationKind, Phase};
use crate::domain::water::{ExpanderStatus, WaterLevelRole, WaterLevelSnapshot, WaterLevelState};

pub const SUMP_MIN_RELEASE: Duration = Duration::from_secs(30);
pub const CONTRADICTION_LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatRole {
    SumpMin,
    SumpMax,
    ReservoirMin,
    ReservoirMax,
}

impl FloatRole {
    pub const COUNT: usize = 4;

    pub const ALL: [Self; Self::COUNT] = [
        Self::SumpMin,
        Self::SumpMax,
        Self::ReservoirMin,
        Self::ReservoirMax,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::SumpMin => 0,
            Self::SumpMax => 1,
            Self::ReservoirMin => 2,
            Self::ReservoirMax => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FloatSnapshot {
    pub tripped: [bool; FloatRole::COUNT],
}

impl FloatSnapshot {
    pub fn with(roles: &[FloatRole]) -> Self {
        let mut snapshot = Self::default();
        for role in roles {
            snapshot.tripped[role.index()] = true;
        }
        snapshot
    }

    pub const fn is_tripped(&self, role: FloatRole) -> bool {
        self.tripped[role.index()]
    }

    pub fn power_suspect(&self) -> bool {
        self.tripped.iter().all(|tripped| *tripped)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FloatInput {
    #[default]
    NotFitted,
    Unavailable,
    Reading(FloatSnapshot),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FloatConditions {
    pub unavailable: bool,
    pub sump_min: bool,
    pub sump_max: bool,
    pub reservoir_min: bool,
    pub reservoir_max: bool,
}

impl FloatConditions {
    pub fn from_input(input: FloatInput) -> Self {
        match input {
            FloatInput::NotFitted => Self::default(),
            FloatInput::Unavailable => Self {
                unavailable: true,
                ..Self::default()
            },
            FloatInput::Reading(floats) => Self {
                unavailable: false,
                sump_min: floats.is_tripped(FloatRole::SumpMin),
                sump_max: floats.is_tripped(FloatRole::SumpMax),
                reservoir_min: floats.is_tripped(FloatRole::ReservoirMin),
                reservoir_max: floats.is_tripped(FloatRole::ReservoirMax),
            },
        }
    }

    const fn is_tripped(&self, role: FloatRole) -> bool {
        match role {
            FloatRole::SumpMin => self.sump_min,
            FloatRole::SumpMax => self.sump_max,
            FloatRole::ReservoirMin => self.reservoir_min,
            FloatRole::ReservoirMax => self.reservoir_max,
        }
    }

    pub fn start_blocker(&self, kind: OperationKind) -> Option<Blocker> {
        let change = matches!(kind, OperationKind::WaterChange | OperationKind::FullDrain);
        let fill = kind == OperationKind::FullFill;
        first_blocker(&[
            (
                (change || fill) && self.unavailable,
                Blocker::FloatsUnavailable,
            ),
            (change && self.sump_min, Blocker::FloatSumpMin),
            (self.sump_max, Blocker::FloatSumpMax),
            (!fill && self.reservoir_min, Blocker::FloatReservoirMin),
        ])
    }

    pub fn resume_blocker(&self, kind: OperationKind, phase: Phase) -> Option<Blocker> {
        let change = kind != OperationKind::TopOff;
        first_blocker(&[
            (change && self.unavailable, Blocker::FloatsUnavailable),
            (
                phase != Phase::Settling && self.sump_max,
                Blocker::FloatSumpMax,
            ),
            (
                phase == Phase::Refilling && self.reservoir_min,
                Blocker::FloatReservoirMin,
            ),
        ])
    }
}

fn first_blocker(checks: &[(bool, Blocker)]) -> Option<Blocker> {
    checks
        .iter()
        .find_map(|&(hit, blocker)| hit.then_some(blocker))
}

#[derive(Debug, Clone, Default)]
pub struct SumpMinHold {
    held: bool,
    ok_for: Duration,
}

impl SumpMinHold {
    pub fn apply(&mut self, mut floats: FloatConditions, elapsed: Duration) -> FloatConditions {
        if floats.sump_min {
            self.held = true;
            self.ok_for = Duration::ZERO;
        } else if self.held {
            self.ok_for = self.ok_for.saturating_add(elapsed);
            if floats.unavailable || self.ok_for >= SUMP_MIN_RELEASE {
                self.held = false;
            }
        }
        floats.sump_min |= self.held;
        floats
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Pair {
    suspect: Option<WaterLevelRole>,
    changing_for: Duration,
}

#[derive(Debug, Clone, Default)]
pub struct FloatWatch {
    pairs: [Pair; FloatRole::COUNT],
}

impl FloatWatch {
    pub fn update(
        &mut self,
        floats: FloatConditions,
        levels: Option<&WaterLevelSnapshot>,
        refill_stop: Option<WaterLevelRole>,
        elapsed: Duration,
    ) -> Vec<WaterLevelRole> {
        for float in FloatRole::ALL {
            let (sensor, lie) = match float {
                FloatRole::SumpMin => (Some(WaterLevelRole::SumpPump), WaterLevelState::Wet),
                FloatRole::SumpMax => (refill_stop, WaterLevelState::Dry),
                FloatRole::ReservoirMin => {
                    (Some(WaterLevelRole::SumpReserve), WaterLevelState::Wet)
                }
                FloatRole::ReservoirMax => {
                    (Some(WaterLevelRole::ReservoirFull), WaterLevelState::Dry)
                }
            };
            let reading = sensor
                .zip(levels)
                .map(|(role, levels)| levels.get(role))
                .filter(|reading| !reading.faulty && !floats.unavailable);
            let pair = &mut self.pairs[float.index()];
            let Some(reading) = reading else {
                pair.changing_for = Duration::ZERO;
                continue;
            };
            let contradicts = floats.is_tripped(float) && reading.state == lie;
            if contradicts == pair.suspect.is_some() {
                pair.changing_for = Duration::ZERO;
                continue;
            }
            pair.changing_for = pair.changing_for.saturating_add(elapsed);
            if pair.changing_for >= CONTRADICTION_LIMIT {
                pair.suspect = contradicts.then_some(reading.role);
                pair.changing_for = Duration::ZERO;
            }
        }
        self.pairs.iter().filter_map(|pair| pair.suspect).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum FloatState {
    Ok,
    Tripped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct FloatsMetricsDto {
    pub available: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub sump_min: Option<FloatState>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub sump_max: Option<FloatState>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reservoir_min: Option<FloatState>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reservoir_max: Option<FloatState>,
    pub power_suspect: bool,
    pub suspect_sensors: Vec<WaterLevelRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub expander: Option<ExpanderStatus>,
}

impl FloatsMetricsDto {
    pub fn new(
        floats: Option<FloatSnapshot>,
        suspect_sensors: Vec<WaterLevelRole>,
        expander: Option<ExpanderStatus>,
    ) -> Self {
        let state = |role| {
            floats.map(|floats| {
                if floats.is_tripped(role) {
                    FloatState::Tripped
                } else {
                    FloatState::Ok
                }
            })
        };
        Self {
            available: floats.is_some(),
            sump_min: state(FloatRole::SumpMin),
            sump_max: state(FloatRole::SumpMax),
            reservoir_min: state(FloatRole::ReservoirMin),
            reservoir_max: state(FloatRole::ReservoirMax),
            power_suspect: floats.is_some_and(|floats| floats.power_suspect()),
            suspect_sensors,
            expander,
        }
    }
}

#[cfg(test)]
mod tests;
