use tokio::time::Instant;

use super::{Expander, ExpanderRegisters};
use crate::domain::floats::FloatRole;
use crate::domain::water::ExpanderStatus;
use crate::ports::outbound::{FloatPins, PinsFault};

pub struct ExpanderFloatPins<R> {
    expander: Expander<R>,
    pins: [u8; FloatRole::COUNT],
}

impl<R: ExpanderRegisters> ExpanderFloatPins<R> {
    pub fn new(expander: Expander<R>, pins: [u8; FloatRole::COUNT]) -> Self {
        let inputs = expander.config().inputs();
        for pin in pins {
            assert!(
                pin < 16 && inputs & (1_u16 << pin) != 0,
                "float pin {pin} is not an input of the expander"
            );
        }
        Self { expander, pins }
    }
}

impl<R: ExpanderRegisters> FloatPins for ExpanderFloatPins<R> {
    fn read_raw(
        &mut self,
        now: Instant,
    ) -> Result<[(FloatRole, bool); FloatRole::COUNT], PinsFault> {
        let bits = self.expander.read_inputs(now)?;
        Ok(FloatRole::ALL.map(|role| (role, bits & (1_u16 << self.pins[role.index()]) != 0)))
    }

    fn expander(&self) -> Option<ExpanderStatus> {
        Some(self.expander.status())
    }
}
