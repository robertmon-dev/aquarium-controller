use std::cell::RefCell;
use std::rc::Rc;

use super::{BusFault, ExpanderConfig, ExpanderRegisters, BLOCK_LEN, GPIO, GPPU, IODIR, OLAT};

const POWER_ON: [u8; BLOCK_LEN] = {
    let mut registers = [0_u8; BLOCK_LEN];
    registers[IODIR as usize] = 0xFF;
    registers[IODIR as usize + 1] = 0xFF;
    registers
};

struct Chip {
    registers: [u8; BLOCK_LEN],
    inputs: u16,
    present: bool,
    ignores_writes: bool,
    skip: usize,
    failures: usize,
    transactions: usize,
    writes: usize,
}

#[derive(Clone)]
pub(crate) struct FakeMcp23017(Rc<RefCell<Chip>>);

impl FakeMcp23017 {
    pub(crate) fn new() -> Self {
        Self(Rc::new(RefCell::new(Chip {
            registers: POWER_ON,
            inputs: 0,
            present: true,
            ignores_writes: false,
            skip: 0,
            failures: 0,
            transactions: 0,
            writes: 0,
        })))
    }

    pub(crate) fn configured(config: ExpanderConfig) -> Self {
        let chip = Self::new();
        chip.poke(IODIR, config.inputs());
        chip.poke(GPPU, config.pullups());
        chip
    }

    pub(crate) fn unplug(&self) {
        self.0.borrow_mut().present = false;
    }

    pub(crate) fn plug(&self) {
        self.0.borrow_mut().present = true;
    }

    pub(crate) fn power_on_reset(&self) {
        self.0.borrow_mut().registers = POWER_ON;
    }

    pub(crate) fn ignore_writes(&self, ignores: bool) {
        self.0.borrow_mut().ignores_writes = ignores;
    }

    pub(crate) fn fail_next(&self, transactions: usize) {
        self.fail_after(0, transactions);
    }

    pub(crate) fn fail_after(&self, skip: usize, transactions: usize) {
        let mut chip = self.0.borrow_mut();
        chip.skip = skip;
        chip.failures = transactions;
    }

    pub(crate) fn set_inputs(&self, inputs: u16) {
        self.0.borrow_mut().inputs = inputs;
    }

    pub(crate) fn word(&self, register: u8) -> u16 {
        let chip = self.0.borrow();
        let at = register as usize;
        u16::from_le_bytes([chip.registers[at], chip.registers[at + 1]])
    }

    pub(crate) fn transactions(&self) -> usize {
        self.0.borrow().transactions
    }

    pub(crate) fn writes(&self) -> usize {
        self.0.borrow().writes
    }

    pub(crate) fn poke(&self, register: u8, value: u16) {
        let at = register as usize;
        self.0.borrow_mut().registers[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
}

impl Chip {
    fn answers(&mut self) -> Result<(), BusFault> {
        self.transactions += 1;
        if !self.present {
            return Err(BusFault);
        }
        if self.skip > 0 {
            self.skip -= 1;
            return Ok(());
        }
        if self.failures > 0 {
            self.failures -= 1;
            return Err(BusFault);
        }
        Ok(())
    }
}

impl ExpanderRegisters for FakeMcp23017 {
    fn write(&mut self, register: u8, bytes: &[u8]) -> Result<(), BusFault> {
        let mut chip = self.0.borrow_mut();
        chip.answers()?;
        chip.writes += 1;
        let ignores = chip.ignores_writes;
        let at = register as usize;
        let target = chip
            .registers
            .get_mut(at..at + bytes.len())
            .ok_or(BusFault)?;
        if !ignores {
            target.copy_from_slice(bytes);
        }
        Ok(())
    }

    fn read(&mut self, register: u8, buffer: &mut [u8]) -> Result<(), BusFault> {
        let mut chip = self.0.borrow_mut();
        chip.answers()?;
        let mut image = chip.registers;
        let gpio = GPIO as usize;
        let word = |register: u8| {
            u16::from_le_bytes([image[register as usize], image[register as usize + 1]])
        };
        let iodir = word(IODIR);
        let gpio_value = (chip.inputs & iodir) | (word(OLAT) & !iodir);
        image[gpio..gpio + 2].copy_from_slice(&gpio_value.to_le_bytes());
        let at = register as usize;
        let source = image.get(at..at + buffer.len()).ok_or(BusFault)?;
        buffer.copy_from_slice(source);
        Ok(())
    }
}
