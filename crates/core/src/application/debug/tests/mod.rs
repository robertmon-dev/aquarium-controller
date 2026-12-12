mod faults;
mod hardware;
mod interlocks;
mod ph_floor;
mod run;
mod switching;
mod telemetry;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::application::debug::DebugOutputs;
use crate::domain::debug::{
    DebugConditions, DebugLimits, DebugOutput, DebugOutputDto, DebugStateDto,
};
use crate::domain::floats::FloatConditions;
use crate::domain::flood::FloodProbes;
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot, WaterLevelState};
use crate::ports::outbound::DebugHardware;

pub(super) const LIMITS: DebugLimits = DebugLimits {
    output: Duration::from_secs(600),
    heater: Duration::from_secs(120),
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    SwitchingOn,
    Always,
}

#[derive(Clone, Default)]
pub(super) struct FakeHardware {
    writes: Arc<Mutex<Vec<(DebugOutput, u8)>>>,
    failing: Arc<Mutex<Vec<(DebugOutput, Failure)>>>,
}

impl FakeHardware {
    pub(super) fn writes(&self) -> Vec<(DebugOutput, u8)> {
        self.writes.lock().unwrap().clone()
    }

    pub(super) fn clear(&self) {
        self.writes.lock().unwrap().clear();
    }

    pub(super) fn fail(&self, output: DebugOutput, failure: Failure) {
        self.failing.lock().unwrap().push((output, failure));
    }

    pub(super) fn recover(&self) {
        self.failing.lock().unwrap().clear();
    }
}

impl DebugHardware for FakeHardware {
    fn apply(&mut self, output: DebugOutput, level: u8) -> Result<(), &'static str> {
        let refused = self
            .failing
            .lock()
            .unwrap()
            .iter()
            .any(|(failing, failure)| {
                *failing == output && (*failure == Failure::Always || level > 0)
            });
        if refused {
            return Err("relay refused");
        }
        self.writes.lock().unwrap().push((output, level));
        Ok(())
    }
}

pub(super) fn snapshot(wet: &[WaterLevelRole]) -> WaterLevelSnapshot {
    let mut snapshot = WaterLevelSnapshot::dry();
    for role in wet {
        snapshot.sensors[role.index()].state = WaterLevelState::Wet;
    }
    snapshot
}

pub(super) fn safe() -> DebugConditions {
    DebugConditions {
        flood: Some(FloodProbes {
            reservoir: false,
            sump: false,
        }),
        levels: Some(snapshot(&[
            WaterLevelRole::SumpPump,
            WaterLevelRole::SumpReserve,
        ])),
        floats: FloatConditions::default(),
        tank_celsius: Some(25.0),
        sump_celsius: Some(25.0),
        cutoff_celsius: 30.0,
        ph: Some(7.0),
        ph_floor: 6.4,
        system_drained: false,
    }
}

pub(super) fn leaking() -> DebugConditions {
    DebugConditions {
        flood: Some(FloodProbes {
            reservoir: true,
            sump: false,
        }),
        ..safe()
    }
}

pub(super) fn service() -> (DebugOutputs<FakeHardware>, FakeHardware) {
    let hardware = FakeHardware::default();
    let service = DebugOutputs::new(hardware.clone(), LIMITS);
    service.observe(safe());
    (service, hardware)
}

pub(super) fn output(state: &DebugStateDto, output: DebugOutput) -> DebugOutputDto {
    state
        .outputs
        .iter()
        .find(|dto| dto.group == output.group() && dto.id == output.id())
        .cloned()
        .expect("the output is listed")
}
