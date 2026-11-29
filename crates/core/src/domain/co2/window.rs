use serde::{Deserialize, Serialize};

use super::Co2Settings;
use crate::domain::lighting::LightingSchedule;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct Co2Window {
    pub opens_at_min: u16,
    pub closes_at_min: u16,
}

impl Co2Window {
    pub const fn contains(&self, minute: u16) -> bool {
        self.opens_at_min <= minute && minute < self.closes_at_min
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub minute: u16,
    pub month: u8,
}

pub fn window(month: u8, settings: &Co2Settings) -> Co2Window {
    let (sunrise, sunset) = LightingSchedule::solar_bounds(month);

    Co2Window {
        opens_at_min: sunrise.saturating_sub(settings.open_before_sunrise_min),
        closes_at_min: sunset.saturating_sub(settings.close_before_sunset_min),
    }
}
