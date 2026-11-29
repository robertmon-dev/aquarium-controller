use serde::{Deserialize, Serialize};

use super::{Co2Reason, Co2Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Co2OverrideState {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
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
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Co2Fault {
    OutputError,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct PhLatch {
    #[cfg_attr(feature = "ts-export", ts(type = "number | null"))]
    #[cfg_attr(feature = "openapi", schema(required = true))]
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
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct Co2StatusDto {
    pub open: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<Co2Reason>,
    pub mode: Co2Mode,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub override_expires_in_s: Option<u32>,
    pub manual_lock: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ph_latch: Option<PhLatch>,
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub lockout_unsaved: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub window: Option<Co2Window>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub fault: Option<Co2Fault>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct SetCo2OverrideRequest {
    pub state: Co2OverrideState,
    pub duration_s: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct SetCo2LockRequest {
    pub locked: bool,
}
