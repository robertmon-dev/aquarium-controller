mod dto;
mod rules;

use std::time::Duration;

use serde::Serialize;

use super::heater::HeaterId;
use super::lighting::RgbwChannel;
use super::pump::PumpId;
use super::reservoir::ReservoirChannel;

pub use dto::{DebugBlockedDto, DebugInterlocksDto, DebugOutputDto, DebugStateDto};
pub use rules::{blocker, dependent, drained_blocker, DebugBlocker, DebugConditions, Running};

pub const FULL_LEVEL: u8 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum DebugGroup {
    Pumps,
    Reservoir,
    Heaters,
    Rgbw,
    SumpLight,
    Co2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugOutput {
    Pump(PumpId),
    Reservoir(ReservoirChannel),
    Heater(HeaterId),
    Rgbw(RgbwChannel),
    SumpLight,
    Co2,
}

impl DebugOutput {
    pub const COUNT: usize = 16;

    pub const ALL: [Self; Self::COUNT] = [
        Self::Pump(PumpId::Return),
        Self::Pump(PumpId::Uv),
        Self::Pump(PumpId::Makeup),
        Self::Pump(PumpId::Drain),
        Self::Reservoir(ReservoirChannel::RoValve),
        Self::Reservoir(ReservoirChannel::Booster),
        Self::Reservoir(ReservoirChannel::TapValve),
        Self::Reservoir(ReservoirChannel::Mixer),
        Self::Heater(HeaterId::Tank),
        Self::Heater(HeaterId::Sump),
        Self::Rgbw(RgbwChannel::Red),
        Self::Rgbw(RgbwChannel::Green),
        Self::Rgbw(RgbwChannel::Blue),
        Self::Rgbw(RgbwChannel::White),
        Self::SumpLight,
        Self::Co2,
    ];

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|output| *output == self)
            .expect("every output is listed in ALL")
    }

    pub const fn group(self) -> DebugGroup {
        match self {
            Self::Pump(_) => DebugGroup::Pumps,
            Self::Reservoir(_) => DebugGroup::Reservoir,
            Self::Heater(_) => DebugGroup::Heaters,
            Self::Rgbw(_) => DebugGroup::Rgbw,
            Self::SumpLight => DebugGroup::SumpLight,
            Self::Co2 => DebugGroup::Co2,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Pump(id) => id.name(),
            Self::Reservoir(channel) => channel.name(),
            Self::Heater(id) => id.name(),
            Self::Rgbw(channel) => channel.name(),
            Self::SumpLight => "light",
            Self::Co2 => "valve",
        }
    }

    pub const fn is_pwm(self) -> bool {
        matches!(self, Self::Rgbw(_))
    }

    pub const fn is_light(self) -> bool {
        matches!(self, Self::Rgbw(_) | Self::SumpLight)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DebugLimits {
    pub output: Duration,
    pub heater: Duration,
}

impl DebugLimits {
    pub const fn limit(self, output: DebugOutput) -> Duration {
        match output {
            DebugOutput::Heater(_) => self.heater,
            _ => self.output,
        }
    }

    pub fn duration(
        self,
        output: DebugOutput,
        requested_s: Option<u32>,
    ) -> Result<Duration, &'static str> {
        let limit = self.limit(output);

        match requested_s {
            None => Ok(limit),
            Some(0) => Err("duration_s must be at least 1"),
            Some(seconds) if u64::from(seconds) > limit.as_secs() => {
                Err("duration_s exceeds the debug limit for this output")
            }
            Some(seconds) => Ok(Duration::from_secs(u64::from(seconds))),
        }
    }
}

pub fn validate_level(output: DebugOutput, level: u8) -> Result<(), &'static str> {
    if level > FULL_LEVEL {
        return Err("duty_percent must be between 0 and 100");
    }

    if !output.is_pwm() && level != 0 && level != FULL_LEVEL {
        return Err("this output only switches on or off");
    }

    Ok(())
}

#[cfg(test)]
mod tests;
