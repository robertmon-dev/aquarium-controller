use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Co2Reason {
    ManualLock,
    PhLow,
    Leak,
    SnapshotStale,
    PhUnavailable,
    PumpsUnsupervised,
    ReturnOff,
    TankOverflow,
    CirculationStarved,
    WaterMoving,
    ManualOff,
    TimeUnavailable,
    OutsideWindow,
}

impl Co2Reason {
    pub const fn name(self) -> &'static str {
        match self {
            Self::ManualLock => "manual_lock",
            Self::PhLow => "ph_low",
            Self::Leak => "leak",
            Self::SnapshotStale => "snapshot_stale",
            Self::PhUnavailable => "ph_unavailable",
            Self::PumpsUnsupervised => "pumps_unsupervised",
            Self::ReturnOff => "return_off",
            Self::TankOverflow => "tank_overflow",
            Self::CirculationStarved => "circulation_starved",
            Self::WaterMoving => "water_moving",
            Self::ManualOff => "manual_off",
            Self::TimeUnavailable => "time_unavailable",
            Self::OutsideWindow => "outside_window",
        }
    }
}
