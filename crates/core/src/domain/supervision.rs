use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum LoopName {
    Flood,
    Heaters,
    Co2,
    Pumps,
    Reservoir,
    Levels,
    Floats,
    Telemetry,
    Lighting,
    SumpLight,
    Debug,
    Main,
}

impl LoopName {
    pub const ALL: [Self; 12] = [
        Self::Flood,
        Self::Heaters,
        Self::Co2,
        Self::Pumps,
        Self::Reservoir,
        Self::Levels,
        Self::Floats,
        Self::Telemetry,
        Self::Lighting,
        Self::SumpLight,
        Self::Debug,
        Self::Main,
    ];

    pub const fn code(self) -> u8 {
        self as u8 + 1
    }

    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|name| name.code() == code)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flood => "flood",
            Self::Heaters => "heaters",
            Self::Co2 => "co2",
            Self::Pumps => "pumps",
            Self::Reservoir => "reservoir",
            Self::Levels => "levels",
            Self::Floats => "floats",
            Self::Telemetry => "telemetry",
            Self::Lighting => "lighting",
            Self::SumpLight => "sump_light",
            Self::Debug => "debug",
            Self::Main => "main",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum ResetReason {
    PowerOn,
    Software,
    External,
    Panic,
    TaskWatchdog,
    InterruptWatchdog,
    OtherWatchdog,
    Brownout,
    DeepSleep,
    Unknown,
}

impl ResetReason {
    pub const fn is_unexpected(self) -> bool {
        matches!(
            self,
            Self::Panic
                | Self::TaskWatchdog
                | Self::InterruptWatchdog
                | Self::OtherWatchdog
                | Self::Brownout
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastReset {
    pub reason: ResetReason,
    pub stalled_loop: Option<LoopName>,
    pub boot_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct LastResetDto {
    pub reason: ResetReason,
    pub unexpected: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stalled_loop: Option<LoopName>,
    pub boot_id: u32,
}

impl From<LastReset> for LastResetDto {
    fn from(reset: LastReset) -> Self {
        Self {
            reason: reset.reason,
            unexpected: reset.reason.is_unexpected(),
            stalled_loop: reset.stalled_loop,
            boot_id: reset.boot_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum WatchdogState {
    Armed,
    Stalled,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct LoopHealthDto {
    pub name: LoopName,
    pub silent_ms: u32,
    pub max_silent_ms: u32,
    pub budget_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct WatchdogDto {
    pub state: WatchdogState,
    pub loops: Vec<LoopHealthDto>,
}

impl WatchdogDto {
    pub const UNAVAILABLE: Self = Self {
        state: WatchdogState::Unavailable,
        loops: Vec::new(),
    };
}

#[cfg(test)]
mod tests;
