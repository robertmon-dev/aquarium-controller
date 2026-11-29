use tokio::time::Instant;

use crate::domain::water::{ExpanderStatus, WaterLevelRole, WaterLevelSnapshot};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelSample {
    pub levels: WaterLevelSnapshot,
    pub measured_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinsFault {
    Unavailable,
    Reset,
}

pub trait WaterLevelPins {
    fn read_raw(
        &mut self,
        now: Instant,
    ) -> Result<[(WaterLevelRole, bool); WaterLevelRole::COUNT], PinsFault>;

    fn expander(&self) -> Option<ExpanderStatus> {
        None
    }
}

pub trait WaterLevelSink {
    fn publish(&self, snapshot: WaterLevelSnapshot);

    fn report_expander(&self, _status: ExpanderStatus) {}
}

pub trait WaterLevelSource {
    fn levels(&self) -> Option<LevelSample>;

    fn expander(&self) -> Option<ExpanderStatus> {
        None
    }
}
