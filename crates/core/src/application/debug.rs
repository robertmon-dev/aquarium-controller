mod conditions;
mod hardware;
mod ph_floor;
mod run;
mod state;
mod telemetry;

use std::sync::{Mutex, MutexGuard};

use tokio::time::Instant;

use self::state::Inner;
use crate::domain::debug::{
    validate_level, DebugConditions, DebugLimits, DebugOutput, DebugStateDto,
};
use crate::ports::inbound::{DebugControl, DebugError};
use crate::ports::outbound::DebugHardware;

pub use conditions::{DebugSources, DebugTiming};
pub use hardware::DebugPorts;
pub use ph_floor::stored_ph_floor;
pub use run::debug_loop;

pub struct DebugOutputs<W> {
    inner: Mutex<Inner<W>>,
    limits: DebugLimits,
}

impl<W: DebugHardware> DebugOutputs<W> {
    pub fn new(hardware: W, limits: DebugLimits) -> Self {
        Self {
            inner: Mutex::new(Inner::new(hardware)),
            limits,
        }
    }

    pub fn observe(&self, conditions: DebugConditions) {
        self.lock().conditions = conditions;
    }

    pub fn tick(&self, now: Instant) {
        let mut inner = self.lock();
        inner.expire(now);
        inner.enforce();
    }

    fn lock(&self) -> MutexGuard<'_, Inner<W>> {
        self.inner.lock().expect("debug outputs mutex poisoned")
    }
}

impl<W: DebugHardware> DebugControl for DebugOutputs<W> {
    fn state(&self) -> DebugStateDto {
        self.lock().state(Instant::now())
    }

    fn set(
        &self,
        output: DebugOutput,
        level: u8,
        duration_s: Option<u32>,
    ) -> Result<DebugStateDto, DebugError> {
        validate_level(output, level).map_err(DebugError::Invalid)?;
        let now = Instant::now();
        let mut inner = self.lock();

        if level == 0 {
            inner.switch_off(output).map_err(DebugError::Hardware)?;
            return Ok(inner.state(now));
        }

        let duration = self
            .limits
            .duration(output, duration_s)
            .map_err(DebugError::Invalid)?;
        if let Some(blocker) = inner.blocker(output) {
            return Err(DebugError::Blocked(blocker));
        }
        inner
            .switch_on(output, level, now + duration)
            .map_err(DebugError::Hardware)?;

        Ok(inner.state(now))
    }

    fn all_off(&self) -> Result<DebugStateDto, DebugError> {
        let mut inner = self.lock();
        inner.all_off().map_err(DebugError::Hardware)?;
        Ok(inner.state(Instant::now()))
    }

    fn set_interlocks(&self, enabled: bool) -> DebugStateDto {
        let mut inner = self.lock();
        inner.interlocks = enabled;
        inner.enforce();
        inner.state(Instant::now())
    }
}

#[cfg(test)]
mod tests;
