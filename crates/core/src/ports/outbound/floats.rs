use tokio::time::Instant;

use super::PinsFault;
use crate::domain::floats::{FloatRole, FloatSnapshot};
use crate::domain::water::ExpanderStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FloatSample {
    pub floats: FloatSnapshot,
    pub measured_at: Instant,
}

pub trait FloatPins {
    fn read_raw(
        &mut self,
        now: Instant,
    ) -> Result<[(FloatRole, bool); FloatRole::COUNT], PinsFault>;

    fn expander(&self) -> Option<ExpanderStatus> {
        None
    }
}

pub trait FloatSink {
    fn publish(&self, floats: FloatSnapshot);

    fn report_expander(&self, _status: ExpanderStatus) {}
}

pub trait FloatSource {
    fn floats(&self) -> Option<FloatSample>;

    fn expander(&self) -> Option<ExpanderStatus> {
        None
    }
}
