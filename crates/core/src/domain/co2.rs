mod settings;

pub use settings::{Co2Settings, Co2SettingsPatch};

pub const MAX_OFFSET_MIN: u16 = 180;
pub const MIN_PH_FLOOR: f32 = 5.5;
pub const MAX_PH_FLOOR: f32 = 7.5;
pub const MIN_PH_TRIP_S: u32 = 10;
pub const MAX_PH_TRIP_S: u32 = 600;
pub const MAX_OVERRIDE_S: u32 = 14_400;

#[cfg(test)]
mod tests;
