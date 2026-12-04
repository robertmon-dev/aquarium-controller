use core::time::Duration;

use tokio::time::Instant;

use crate::domain::water::{ExpanderState, ExpanderStatus, WaterLevelRole};
use crate::ports::outbound::water_level::{PinsFault, WaterLevelPins};
use crate::protocol::ds18b20::BusRecovery;

pub(crate) const IODIR: u8 = 0x00;
pub(crate) const IPOL: u8 = 0x02;
pub(crate) const IOCON: u8 = 0x0A;
pub(crate) const GPPU: u8 = 0x0C;
pub(crate) const GPIO: u8 = 0x12;
pub(crate) const OLAT: u8 = 0x14;
pub(crate) const BLOCK_LEN: usize = 0x16;

const OUTPUT_ONLY_PINS: u16 = (1 << 7) | (1 << 15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusFault;

pub trait ExpanderRegisters {
    fn write(&mut self, register: u8, bytes: &[u8]) -> Result<(), BusFault>;
    fn read(&mut self, register: u8, buffer: &mut [u8]) -> Result<(), BusFault>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpanderConfig {
    inputs: u16,
    pullups: u16,
}

impl ExpanderConfig {
    pub const fn new(inputs: u16, pullups: u16) -> Self {
        assert!(
            inputs & OUTPUT_ONLY_PINS == 0,
            "GPA7 and GPB7 are output-only on current MCP23017 silicon"
        );
        Self { inputs, pullups }
    }

    pub const fn inputs(&self) -> u16 {
        self.inputs
    }

    pub const fn pullups(&self) -> u16 {
        self.pullups
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpanderFault {
    Unavailable,
    Reset,
}

struct Block([u8; BLOCK_LEN]);

impl Block {
    fn word(&self, register: u8) -> u16 {
        let at = register as usize;
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }

    fn matches(&self, config: &ExpanderConfig) -> bool {
        self.word(IODIR) == config.inputs
            && self.word(GPPU) == config.pullups
            && self.word(OLAT) == 0
            && self.word(IPOL) == 0
            && self.word(IOCON) == 0
    }

    fn levels(&self) -> u16 {
        self.word(GPIO)
    }
}

pub struct Expander<R> {
    registers: R,
    config: ExpanderConfig,
    recovery: BusRecovery,
    state: ExpanderState,
    restores: u32,
    configured: bool,
    failing: bool,
}

impl<R: ExpanderRegisters> Expander<R> {
    pub fn new(
        registers: R,
        config: ExpanderConfig,
        retry_min: Duration,
        retry_max: Duration,
        now: Instant,
    ) -> Self {
        Self {
            registers,
            config,
            recovery: BusRecovery::new(retry_min, retry_max, now),
            state: ExpanderState::Unreachable,
            restores: 0,
            configured: false,
            failing: false,
        }
    }

    pub fn config(&self) -> ExpanderConfig {
        self.config
    }

    pub fn status(&self) -> ExpanderStatus {
        ExpanderStatus {
            state: self.state,
            restores: self.restores,
        }
    }

    pub fn read_inputs(&mut self, now: Instant) -> Result<u16, ExpanderFault> {
        if !self.recovery.is_ready() {
            if !self.recovery.attempt_due(now) {
                return Err(ExpanderFault::Unavailable);
            }
            return self.attempt(now);
        }

        match self.read_block() {
            Ok(block) if block.matches(&self.config) => Ok(block.levels() & self.config.inputs),
            Ok(_) => {
                tracing::warn!("MCP23017 lost its configuration");
                self.restore(now)
            }
            Err(BusFault) => {
                tracing::warn!("MCP23017 stopped responding");
                self.recovery.lost(now);
                self.state = ExpanderState::Unreachable;
                Err(ExpanderFault::Unavailable)
            }
        }
    }

    fn attempt(&mut self, now: Instant) -> Result<u16, ExpanderFault> {
        match self.read_block() {
            Ok(block) if block.matches(&self.config) => {
                self.ready();
                Ok(block.levels() & self.config.inputs)
            }
            Ok(_) => self.restore(now),
            Err(BusFault) => Err(self.unreachable(now)),
        }
    }

    fn restore(&mut self, now: Instant) -> Result<u16, ExpanderFault> {
        let was_configured = self.configured;
        if self.write_config().is_err() {
            return Err(self.unreachable(now));
        }

        match self.read_block() {
            Err(BusFault) => Err(self.unreachable(now)),
            Ok(block) if !block.matches(&self.config) => Err(self.rejected(now)),
            Ok(block) => {
                self.ready();
                if was_configured {
                    self.restores = self.restores.saturating_add(1);
                    tracing::warn!(restores = self.restores, "MCP23017 configuration restored");
                    Err(ExpanderFault::Reset)
                } else {
                    Ok(block.levels() & self.config.inputs)
                }
            }
        }
    }

    fn ready(&mut self) {
        self.recovery.succeeded();
        if self.state != ExpanderState::Ready {
            tracing::info!("MCP23017 ready");
        }
        self.state = ExpanderState::Ready;
        self.configured = true;
        self.failing = false;
    }

    fn unreachable(&mut self, now: Instant) -> ExpanderFault {
        let retry_in = self.recovery.failed(now);
        if !self.failing || self.state != ExpanderState::Unreachable {
            tracing::warn!(retry_in_s = retry_in.as_secs(), "MCP23017 unreachable");
        }
        self.state = ExpanderState::Unreachable;
        self.failing = true;
        ExpanderFault::Unavailable
    }

    fn rejected(&mut self, now: Instant) -> ExpanderFault {
        let retry_in = self.recovery.failed(now);
        if self.state != ExpanderState::Rejected {
            tracing::warn!(
                retry_in_s = retry_in.as_secs(),
                "MCP23017 does not keep its configuration"
            );
        }
        self.state = ExpanderState::Rejected;
        self.failing = true;
        ExpanderFault::Unavailable
    }

    fn read_block(&mut self) -> Result<Block, BusFault> {
        let mut block = [0_u8; BLOCK_LEN];
        self.registers.read(IODIR, &mut block)?;
        Ok(Block(block))
    }

    fn write_config(&mut self) -> Result<(), BusFault> {
        self.registers.write(IOCON, &[0x00, 0x00])?;
        self.registers.write(IPOL, &[0x00, 0x00])?;
        self.registers.write(OLAT, &[0x00, 0x00])?;
        self.registers
            .write(GPPU, &self.config.pullups.to_le_bytes())?;
        self.registers
            .write(IODIR, &self.config.inputs.to_le_bytes())
    }
}

impl From<ExpanderFault> for PinsFault {
    fn from(fault: ExpanderFault) -> Self {
        match fault {
            ExpanderFault::Unavailable => Self::Unavailable,
            ExpanderFault::Reset => Self::Reset,
        }
    }
}

pub struct LevelPins<R> {
    expander: Expander<R>,
    pins: [u8; WaterLevelRole::COUNT],
}

impl<R: ExpanderRegisters> LevelPins<R> {
    pub fn new(expander: Expander<R>, pins: [u8; WaterLevelRole::COUNT]) -> Self {
        let inputs = expander.config().inputs();
        for pin in pins {
            assert!(
                pin < 16 && inputs & (1_u16 << pin) != 0,
                "level pin {pin} is not an input of the expander"
            );
        }
        Self { expander, pins }
    }
}

impl<R: ExpanderRegisters> WaterLevelPins for LevelPins<R> {
    fn read_raw(
        &mut self,
        now: Instant,
    ) -> Result<[(WaterLevelRole, bool); WaterLevelRole::COUNT], PinsFault> {
        let bits = self.expander.read_inputs(now)?;
        Ok(WaterLevelRole::ALL.map(|role| {
            let pin = self.pins[role.index()];
            (role, bits & (1_u16 << pin) != 0)
        }))
    }

    fn expander(&self) -> Option<ExpanderStatus> {
        Some(self.expander.status())
    }
}

mod floats;

pub use floats::ExpanderFloatPins;

#[cfg(test)]
pub(crate) mod fake;

#[cfg(test)]
mod tests;
