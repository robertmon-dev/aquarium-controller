use serde::{Deserialize, Serialize};

use super::{window, Co2Lockout, Co2OverrideState, Co2Settings, LocalTime, MAX_OVERRIDE_S};
use crate::domain::metrics::{Ph, TankTelemetryDto};
use crate::domain::pump::{OperationState, Supervision};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum Co2Reason {
    ManualLock,
    SystemDrained,
    PhLow,
    Leak,
    SnapshotStale,
    FloodUnavailable,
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
            Self::SystemDrained => "system_drained",
            Self::PhLow => "ph_low",
            Self::Leak => "leak",
            Self::SnapshotStale => "snapshot_stale",
            Self::FloodUnavailable => "flood_unavailable",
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
    pub flood_known: bool,
    pub snapshot_fresh: bool,
    pub system_drained: bool,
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
        flood_known: false,
        snapshot_fresh: false,
        system_drained: true,
    };

    pub fn from_snapshot(
        snapshot: &TankTelemetryDto,
        ph: Option<f32>,
        snapshot_fresh: bool,
    ) -> Self {
        let pumps = &snapshot.pumps;
        let levels = &snapshot.water_level;

        Self {
            ph: ph.and_then(plausible_ph),
            pumps_supervised: pumps.supervision == Supervision::Active,
            return_on: pumps.return_pump && pumps.return_confirmed,
            drain_on: pumps.drain,
            makeup_on: pumps.makeup,
            operation_active: pumps.operation_state != OperationState::Idle,
            tank_overflow: levels.available && (levels.main_tank.wet || levels.main_tank.faulty),
            circulation_starved: pumps.circulation_starved,
            leak: snapshot.leak_detected
                || snapshot.flood.latched
                || snapshot.flood.probes.is_some_and(|probes| probes.wet()),
            flood_known: snapshot.flood.probes.is_some(),
            snapshot_fresh,
            system_drained: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub open: bool,
    pub reason: Option<Co2Reason>,
}

impl Decision {
    const OPEN: Self = Self {
        open: true,
        reason: None,
    };

    const fn closed(reason: Co2Reason) -> Self {
        Self {
            open: false,
            reason: Some(reason),
        }
    }
}

pub fn blocker(lockout: &Co2Lockout, conditions: &Co2Conditions) -> Option<Co2Reason> {
    let water_moving = conditions.operation_active || conditions.drain_on || conditions.makeup_on;

    [
        (lockout.manual_lock, Co2Reason::ManualLock),
        (conditions.system_drained, Co2Reason::SystemDrained),
        (lockout.ph_latch.is_some(), Co2Reason::PhLow),
        (conditions.leak, Co2Reason::Leak),
        (!conditions.snapshot_fresh, Co2Reason::SnapshotStale),
        (!conditions.flood_known, Co2Reason::FloodUnavailable),
        (conditions.ph.is_none(), Co2Reason::PhUnavailable),
        (!conditions.pumps_supervised, Co2Reason::PumpsUnsupervised),
        (!conditions.return_on, Co2Reason::ReturnOff),
        (conditions.tank_overflow, Co2Reason::TankOverflow),
        (
            conditions.circulation_starved,
            Co2Reason::CirculationStarved,
        ),
        (water_moving, Co2Reason::WaterMoving),
    ]
    .into_iter()
    .find_map(|(active, reason)| active.then_some(reason))
}

pub fn decide(
    time: Option<LocalTime>,
    settings: &Co2Settings,
    lockout: &Co2Lockout,
    conditions: &Co2Conditions,
    forced: Option<Co2OverrideState>,
) -> Decision {
    if let Some(reason) = blocker(lockout, conditions) {
        return Decision::closed(reason);
    }

    match forced {
        Some(Co2OverrideState::Off) => return Decision::closed(Co2Reason::ManualOff),
        Some(Co2OverrideState::On) => return Decision::OPEN,
        None => {}
    }

    let Some(time) = time.filter(|time| (1..=12).contains(&time.month)) else {
        return Decision::closed(Co2Reason::TimeUnavailable);
    };

    if window(time.month, settings).contains(time.minute) {
        Decision::OPEN
    } else {
        Decision::closed(Co2Reason::OutsideWindow)
    }
}

pub fn validate_override(duration_s: u32) -> Result<(), &'static str> {
    if (1..=MAX_OVERRIDE_S).contains(&duration_s) {
        Ok(())
    } else {
        Err("duration_s must be between 1 and 14400 seconds")
    }
}

pub fn plausible_ph(value: f32) -> Option<f32> {
    Ph::new(value).ok().map(|ph| ph.value())
}
