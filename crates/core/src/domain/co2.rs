mod decision;
mod settings;
mod status;
mod window;

pub use decision::{
    blocker, decide, plausible_ph, validate_override, Co2Conditions, Co2Reason, Decision,
};
pub use settings::{Co2Settings, Co2SettingsPatch};
pub use status::{
    Co2Fault, Co2Lockout, Co2Mode, Co2OverrideState, Co2StatusDto, PhLatch, SetCo2LockRequest,
    SetCo2OverrideRequest,
};
pub use window::{window, Co2Window, LocalTime};

pub const MAX_OFFSET_MIN: u16 = 180;
pub const MIN_PH_FLOOR: f32 = 5.5;
pub const MAX_PH_FLOOR: f32 = 7.5;
pub const MIN_PH_TRIP_S: u32 = 10;
pub const MAX_PH_TRIP_S: u32 = 600;
pub const PH_RESET_MARGIN: f32 = 0.05;
pub const MAX_OVERRIDE_S: u32 = 14_400;

#[cfg(test)]
mod tests;
