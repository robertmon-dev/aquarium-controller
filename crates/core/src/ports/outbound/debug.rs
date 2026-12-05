use crate::domain::debug::DebugOutput;
use crate::domain::flood::FloodProbes;

pub trait DebugHardware {
    fn apply(&mut self, output: DebugOutput, level: u8) -> Result<(), &'static str>;
}

pub trait FloodProbeSource {
    fn probes(&self) -> Option<FloodProbes>;
}

impl<T: FloodProbeSource> FloodProbeSource for Option<T> {
    fn probes(&self) -> Option<FloodProbes> {
        self.as_ref().and_then(T::probes)
    }
}
