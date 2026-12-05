use crate::domain::debug::{DebugBlocker, DebugOutput, DebugStateDto};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugError {
    Invalid(&'static str),
    Blocked(DebugBlocker),
    Hardware(&'static str),
}

pub trait DebugControl {
    fn state(&self) -> DebugStateDto;
    fn set(
        &self,
        output: DebugOutput,
        level: u8,
        duration_s: Option<u32>,
    ) -> Result<DebugStateDto, DebugError>;
    fn all_off(&self) -> Result<DebugStateDto, DebugError>;
    fn set_interlocks(&self, enabled: bool) -> DebugStateDto;
}
