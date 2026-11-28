use serde::{Deserialize, Serialize};

use super::{Co2Reason, Co2Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Co2OverrideState {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Co2Mode {
    #[default]
    Auto,
    ManualOn,
    ManualOff,
}

impl Co2Mode {
    pub const fn from_override(over: Option<Co2OverrideState>) -> Self {
        match over {
            None => Self::Auto,
            Some(Co2OverrideState::On) => Self::ManualOn,
            Some(Co2OverrideState::Off) => Self::ManualOff,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Co2Fault {
    OutputError,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct PhLatch {
    #[cfg_attr(feature = "ts-export", ts(type = "number | null"))]
    pub tripped_at_epoch_s: Option<u64>,
    pub ph: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Co2Lockout {
    pub manual_lock: bool,
    pub ph_latch: Option<PhLatch>,
}

impl Co2Lockout {
    pub const SAFE: Self = Self {
        manual_lock: true,
        ph_latch: None,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct Co2StatusDto {
    pub open: bool,
    pub reason: Option<Co2Reason>,
    pub mode: Co2Mode,
    pub override_expires_in_s: Option<u32>,
    pub manual_lock: bool,
    pub ph_latch: Option<PhLatch>,
    pub window: Option<Co2Window>,
    pub fault: Option<Co2Fault>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct SetCo2OverrideRequest {
    pub state: Co2OverrideState,
    pub duration_s: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct SetCo2LockRequest {
    pub locked: bool,
}
