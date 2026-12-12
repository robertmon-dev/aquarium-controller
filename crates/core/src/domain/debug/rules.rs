use serde::Serialize;

use super::DebugOutput;
use crate::domain::floats::FloatConditions;
use crate::domain::flood::FloodProbes;
use crate::domain::heater::HeaterId;
use crate::domain::pump::{LevelConditions, PumpId};
use crate::domain::reservoir::{ReservoirChannel, ReservoirConditions};
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot};

const REFILL_STOP: WaterLevelRole = WaterLevelRole::SumpReturnLevel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum DebugBlocker {
    Leak,
    SumpLow,
    ReturnOff,
    ReservoirEmpty,
    TankOverflow,
    SumpFull,
    SumpHigh,
    ReservoirFull,
    RoValveClosed,
    LevelsUnavailable,
    TemperatureUnavailable,
    OverCutoff,
    PhLow,
    PhUnavailable,
    FloatSumpMin,
    FloatSumpMax,
    FloatReservoirMin,
    FloatReservoirMax,
    SystemDrained,
}

impl DebugBlocker {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Leak => "leak",
            Self::SumpLow => "sump_low",
            Self::ReturnOff => "return_off",
            Self::ReservoirEmpty => "reservoir_empty",
            Self::TankOverflow => "tank_overflow",
            Self::SumpFull => "sump_full",
            Self::SumpHigh => "sump_high",
            Self::ReservoirFull => "reservoir_full",
            Self::RoValveClosed => "ro_valve_closed",
            Self::LevelsUnavailable => "levels_unavailable",
            Self::TemperatureUnavailable => "temperature_unavailable",
            Self::OverCutoff => "over_cutoff",
            Self::PhLow => "ph_low",
            Self::PhUnavailable => "ph_unavailable",
            Self::FloatSumpMin => "float_sump_min",
            Self::FloatSumpMax => "float_sump_max",
            Self::FloatReservoirMin => "float_reservoir_min",
            Self::FloatReservoirMax => "float_reservoir_max",
            Self::SystemDrained => "system_drained",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DebugConditions {
    pub flood: Option<FloodProbes>,
    pub levels: Option<WaterLevelSnapshot>,
    pub floats: FloatConditions,
    pub tank_celsius: Option<f32>,
    pub sump_celsius: Option<f32>,
    pub cutoff_celsius: f32,
    pub ph: Option<f32>,
    pub ph_floor: f32,
    pub system_drained: bool,
}

impl DebugConditions {
    pub const fn unknown() -> Self {
        Self {
            flood: None,
            levels: None,
            floats: FloatConditions {
                unavailable: true,
                sump_min: false,
                sump_max: false,
                reservoir_min: false,
                reservoir_max: false,
            },
            tank_celsius: None,
            sump_celsius: None,
            cutoff_celsius: 0.0,
            ph: None,
            ph_floor: f32::INFINITY,
            system_drained: true,
        }
    }

    fn leaking(&self) -> bool {
        self.flood.is_some_and(FloodProbes::wet)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Running {
    pub return_pump: bool,
    pub ro_valve: bool,
}

pub fn blocker(
    output: DebugOutput,
    conditions: &DebugConditions,
    running: Running,
) -> Option<DebugBlocker> {
    if output.is_light() {
        return None;
    }
    if conditions.leaking() {
        return Some(DebugBlocker::Leak);
    }
    if let Some(float) = float_blocker(output, conditions.floats) {
        return Some(float);
    }

    output_blocker(output, conditions, running).or_else(|| drained_blocker(output, conditions))
}

fn output_blocker(
    output: DebugOutput,
    conditions: &DebugConditions,
    running: Running,
) -> Option<DebugBlocker> {
    match output {
        DebugOutput::Pump(PumpId::Return) => pump_levels(conditions, |levels| {
            levels.sump_low.then_some(DebugBlocker::SumpLow)
        }),
        DebugOutput::Pump(PumpId::Uv) => (!running.return_pump).then_some(DebugBlocker::ReturnOff),
        DebugOutput::Pump(PumpId::Makeup) => pump_levels(conditions, makeup),
        DebugOutput::Pump(PumpId::Drain) => pump_levels(conditions, |_| None),
        DebugOutput::Reservoir(ReservoirChannel::RoValve | ReservoirChannel::TapValve) => {
            barrel(conditions, reservoir_full)
        }
        DebugOutput::Reservoir(ReservoirChannel::Booster) => barrel(conditions, reservoir_full)
            .or_else(|| (!running.ro_valve).then_some(DebugBlocker::RoValveClosed)),
        DebugOutput::Reservoir(ReservoirChannel::Mixer) => barrel(conditions, |barrel| {
            barrel.empty.then_some(DebugBlocker::ReservoirEmpty)
        }),
        DebugOutput::Heater(id) => heater(conditions, id),
        DebugOutput::Co2 => co2(conditions, running),
        DebugOutput::Rgbw(_) | DebugOutput::SumpLight => None,
    }
}

pub fn drained_blocker(output: DebugOutput, conditions: &DebugConditions) -> Option<DebugBlocker> {
    let held = matches!(
        output,
        DebugOutput::Heater(_)
            | DebugOutput::Co2
            | DebugOutput::Pump(PumpId::Return | PumpId::Uv)
    );
    (held && conditions.system_drained).then_some(DebugBlocker::SystemDrained)
}

fn float_blocker(output: DebugOutput, floats: FloatConditions) -> Option<DebugBlocker> {
    let rules: &[(bool, DebugBlocker)] = match output {
        DebugOutput::Pump(PumpId::Return | PumpId::Uv | PumpId::Drain)
        | DebugOutput::Heater(HeaterId::Sump) => &[(floats.sump_min, DebugBlocker::FloatSumpMin)],
        DebugOutput::Pump(PumpId::Makeup) => &[
            (floats.sump_max, DebugBlocker::FloatSumpMax),
            (floats.reservoir_min, DebugBlocker::FloatReservoirMin),
        ],
        DebugOutput::Reservoir(
            ReservoirChannel::RoValve | ReservoirChannel::TapValve | ReservoirChannel::Booster,
        ) => &[(floats.reservoir_max, DebugBlocker::FloatReservoirMax)],
        DebugOutput::Reservoir(ReservoirChannel::Mixer) => {
            &[(floats.reservoir_min, DebugBlocker::FloatReservoirMin)]
        }
        DebugOutput::Heater(HeaterId::Tank)
        | DebugOutput::Rgbw(_)
        | DebugOutput::SumpLight
        | DebugOutput::Co2 => &[],
    };
    rules
        .iter()
        .find_map(|(tripped, blocker)| tripped.then_some(*blocker))
}

pub const fn dependent(output: DebugOutput) -> &'static [DebugOutput] {
    match output {
        DebugOutput::Pump(PumpId::Return) => &[DebugOutput::Pump(PumpId::Uv), DebugOutput::Co2],
        DebugOutput::Reservoir(ReservoirChannel::RoValve) => {
            &[DebugOutput::Reservoir(ReservoirChannel::Booster)]
        }
        _ => &[],
    }
}

fn co2(conditions: &DebugConditions, running: Running) -> Option<DebugBlocker> {
    match conditions.ph.filter(|ph| ph.is_finite()) {
        None => Some(DebugBlocker::PhUnavailable),
        Some(ph) if ph < conditions.ph_floor => Some(DebugBlocker::PhLow),
        Some(_) => (!running.return_pump).then_some(DebugBlocker::ReturnOff),
    }
}

fn reservoir_full(barrel: ReservoirConditions) -> Option<DebugBlocker> {
    barrel.full.then_some(DebugBlocker::ReservoirFull)
}

fn makeup(levels: LevelConditions) -> Option<DebugBlocker> {
    [
        (levels.reservoir_empty, DebugBlocker::ReservoirEmpty),
        (levels.tank_overflow, DebugBlocker::TankOverflow),
        (levels.sump_full, DebugBlocker::SumpFull),
        (levels.sump_high, DebugBlocker::SumpHigh),
    ]
    .into_iter()
    .find_map(|(active, blocker)| active.then_some(blocker))
}

fn pump_levels(
    conditions: &DebugConditions,
    rule: impl FnOnce(LevelConditions) -> Option<DebugBlocker>,
) -> Option<DebugBlocker> {
    match &conditions.levels {
        None => Some(DebugBlocker::LevelsUnavailable),
        Some(snapshot) => rule(LevelConditions::from_snapshot(snapshot, Some(REFILL_STOP))),
    }
}

fn barrel(
    conditions: &DebugConditions,
    rule: impl FnOnce(ReservoirConditions) -> Option<DebugBlocker>,
) -> Option<DebugBlocker> {
    match &conditions.levels {
        None => Some(DebugBlocker::LevelsUnavailable),
        Some(snapshot) => rule(ReservoirConditions::from_snapshot(
            &snapshot.clone().with_plausibility(),
            conditions.flood.map(FloodProbes::wet),
        )),
    }
}

fn heater(conditions: &DebugConditions, id: HeaterId) -> Option<DebugBlocker> {
    let reading = match id {
        HeaterId::Tank => conditions.tank_celsius,
        HeaterId::Sump => conditions.sump_celsius,
    };

    if !reading.is_some_and(f32::is_finite) {
        return Some(DebugBlocker::TemperatureUnavailable);
    }

    let cutoff = conditions.cutoff_celsius;
    let at_cutoff = |celsius: f32| celsius.is_finite() && celsius >= cutoff;
    (cutoff.is_nan()
        || conditions.tank_celsius.is_some_and(at_cutoff)
        || conditions.sump_celsius.is_some_and(at_cutoff))
    .then_some(DebugBlocker::OverCutoff)
}

#[cfg(test)]
mod tests;
