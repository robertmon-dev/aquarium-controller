use serde::{Deserialize, Serialize};

use crate::domain::metrics::TankTelemetryDto;
use crate::domain::pump::{OperationState, Supervision};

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Co2Conditions {
    pub ph: Option<f32>,
    pub pumps_supervised: bool,
    pub return_on: bool,
    pub drain_on: bool,
    pub makeup_on: bool,
    pub operation_active: bool,
    pub tank_overflow: bool,
    pub circulation_starved: bool,
    pub leak: bool,
    pub snapshot_fresh: bool,
}

impl Co2Conditions {
    pub const STALE: Self = Self {
        ph: None,
        pumps_supervised: false,
        return_on: false,
        drain_on: false,
        makeup_on: false,
        operation_active: false,
        tank_overflow: false,
        circulation_starved: false,
        leak: false,
        snapshot_fresh: false,
    };

    pub fn from_snapshot(
        snapshot: &TankTelemetryDto,
        ph: Option<f32>,
        snapshot_fresh: bool,
    ) -> Self {
        let pumps = &snapshot.pumps;
        let levels = &snapshot.water_level;

        Self {
            ph: ph.filter(|value| value.is_finite()),
            pumps_supervised: pumps.supervision == Supervision::Active,
            return_on: pumps.return_pump,
            drain_on: pumps.drain,
            makeup_on: pumps.makeup,
            operation_active: pumps.operation_state != OperationState::Idle,
            tank_overflow: levels.available && (levels.main_tank.wet || levels.main_tank.faulty),
            circulation_starved: pumps.circulation_starved,
            leak: snapshot.leak_detected || snapshot.flood.latched,
            snapshot_fresh,
        }
    }
}
