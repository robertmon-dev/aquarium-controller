use serde::{Deserialize, Serialize};

use super::{MAX_OFFSET_MIN, MAX_PH_FLOOR, MAX_PH_TRIP_S, MIN_PH_FLOOR, MIN_PH_TRIP_S};
use crate::domain::lighting::LightingSchedule;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct Co2Settings {
    pub open_before_sunrise_min: u16,
    pub close_before_sunset_min: u16,
    pub ph_floor: f32,
    pub ph_trip_s: u32,
}

impl Co2Settings {
    pub const DEFAULT: Self = Self {
        open_before_sunrise_min: 60,
        close_before_sunset_min: 60,
        ph_floor: 6.4,
        ph_trip_s: 60,
    };

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.open_before_sunrise_min > MAX_OFFSET_MIN {
            return Err("open_before_sunrise_min must be between 0 and 180");
        }

        if self.close_before_sunset_min > MAX_OFFSET_MIN {
            return Err("close_before_sunset_min must be between 0 and 180");
        }

        if !(MIN_PH_FLOOR..=MAX_PH_FLOOR).contains(&self.ph_floor) {
            return Err("ph_floor must be between 5.5 and 7.5");
        }

        if !(MIN_PH_TRIP_S..=MAX_PH_TRIP_S).contains(&self.ph_trip_s) {
            return Err("ph_trip_s must be between 10 and 600");
        }

        if !self.window_holds_every_month() {
            return Err("the CO2 window must open before it closes in every month");
        }

        Ok(())
    }

    pub(super) fn window_holds_every_month(&self) -> bool {
        (1..=12).all(|month| {
            let (sunrise, sunset) = LightingSchedule::solar_bounds(month);
            sunrise.saturating_sub(self.open_before_sunrise_min)
                < sunset.saturating_sub(self.close_before_sunset_min)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct Co2SettingsPatch {
    #[serde(default)]
    pub open_before_sunrise_min: Option<u16>,

    #[serde(default)]
    pub close_before_sunset_min: Option<u16>,

    #[serde(default)]
    pub ph_floor: Option<f32>,

    #[serde(default)]
    pub ph_trip_s: Option<u32>,
}

impl Co2SettingsPatch {
    pub fn merge_onto(&self, base: Co2Settings) -> Co2Settings {
        Co2Settings {
            open_before_sunrise_min: self
                .open_before_sunrise_min
                .unwrap_or(base.open_before_sunrise_min),
            close_before_sunset_min: self
                .close_before_sunset_min
                .unwrap_or(base.close_before_sunset_min),
            ph_floor: self.ph_floor.unwrap_or(base.ph_floor),
            ph_trip_s: self.ph_trip_s.unwrap_or(base.ph_trip_s),
        }
    }
}
