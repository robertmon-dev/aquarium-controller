use serde::{Deserialize, Serialize};

use crate::domain::floats::FloatConditions;
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot, WaterLevelState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct ReservoirConditions {
    pub empty: bool,
    pub ready: bool,
    pub full: bool,
    pub full_faulty: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leak: Option<bool>,
}

impl ReservoirConditions {
    pub fn from_snapshot(snapshot: &WaterLevelSnapshot, leak: Option<bool>) -> Self {
        let reserve = snapshot.get(WaterLevelRole::SumpReserve);
        let ready = snapshot.get(WaterLevelRole::ReservoirReady);
        let full = snapshot.get(WaterLevelRole::ReservoirFull);

        Self {
            empty: reserve.state == WaterLevelState::Dry || reserve.faulty,
            ready: ready.state == WaterLevelState::Wet && !ready.faulty,
            full: full.state == WaterLevelState::Wet || full.faulty,
            full_faulty: full.faulty,
            leak,
        }
    }

    pub fn with_floats(mut self, floats: FloatConditions) -> Self {
        self.empty |= floats.reservoir_min;
        self.full |= floats.reservoir_max;
        self
    }

    pub const fn leaking(&self) -> bool {
        matches!(self.leak, Some(true))
    }
}

#[cfg(test)]
mod tests;
