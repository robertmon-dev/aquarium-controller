use aquarium_core::domain::floats::FloatRole;
use aquarium_core::domain::pump::PumpId;
use aquarium_core::ports::outbound::{FloatPins, PinsFault};
use tokio::time::Instant;

use super::{Aquarium, Water};

const SUMP_MIN_CM: f64 = 5.5;
const SUMP_MAX_CM: f64 = 36.0;
const RESERVOIR_MIN_L: f64 = 1.5;
const RESERVOIR_MAX_L: f64 = 98.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatFault {
    StuckOk,
    StuckTripped,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FloatRig {
    pub faults: [Option<FloatFault>; FloatRole::COUNT],
    pub dead: bool,
    pub power_lost: bool,
    pub hardware_cut: bool,
}

impl FloatRig {
    pub const WIRED: Self = Self {
        faults: [None; FloatRole::COUNT],
        dead: false,
        power_lost: false,
        hardware_cut: true,
    };
}

impl Aquarium {
    pub fn float_tripped(&self, role: FloatRole) -> bool {
        let Some(rig) = self.floats else {
            return false;
        };
        if rig.power_lost {
            return true;
        }
        match rig.faults[role.index()] {
            Some(FloatFault::StuckOk) => false,
            Some(FloatFault::StuckTripped) => true,
            None => match role {
                FloatRole::SumpMin => self.return_level_cm() < SUMP_MIN_CM,
                FloatRole::SumpMax => self.return_level_cm() >= SUMP_MAX_CM,
                FloatRole::ReservoirMin => self.reservoir_l < RESERVOIR_MIN_L,
                FloatRole::ReservoirMax => self.reservoir_l >= RESERVOIR_MAX_L,
            },
        }
    }

    pub fn cut_by_float(&self, id: PumpId) -> bool {
        if !self.floats.is_some_and(|rig| rig.hardware_cut) {
            return false;
        }
        match id {
            PumpId::Return | PumpId::Uv | PumpId::Drain => self.float_tripped(FloatRole::SumpMin),
            PumpId::Makeup => {
                self.float_tripped(FloatRole::SumpMax)
                    || self.float_tripped(FloatRole::ReservoirMin)
            }
        }
    }
}

pub struct SimFloatPins(pub Water);

impl FloatPins for SimFloatPins {
    fn read_raw(
        &mut self,
        _now: Instant,
    ) -> Result<[(FloatRole, bool); FloatRole::COUNT], PinsFault> {
        let water = self.0.lock().expect("aquarium poisoned");
        if water.floats.is_some_and(|rig| rig.dead) {
            return Err(PinsFault::Unavailable);
        }
        Ok(FloatRole::ALL.map(|role| (role, water.float_tripped(role))))
    }
}
