use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::TcpListener;

use aquarium_core::adapters::inbound::http;
use aquarium_core::adapters::outbound::memory::{InMemoryTelemetryStore, VolatileCalibrationStore};
use aquarium_core::application::{CalibrationService, DebugOutputs};
use aquarium_core::domain::debug::{DebugConditions, DebugLimits, DebugOutput};
use aquarium_core::domain::floats::FloatConditions;
use aquarium_core::domain::flood::FloodProbes;
use aquarium_core::domain::water::{WaterLevelRole, WaterLevelSnapshot, WaterLevelState};
use aquarium_core::ports::outbound::DebugHardware;

use super::{body, calibration_defaults, config, raw, TOKEN};

pub const DEBUG_LIMITS: DebugLimits = DebugLimits {
    output: Duration::from_secs(600),
    heater: Duration::from_secs(120),
};

#[derive(Clone, Default)]
pub struct DebugBench {
    pub failing: Arc<Mutex<Option<DebugOutput>>>,
}

impl DebugHardware for DebugBench {
    fn apply(&mut self, output: DebugOutput, level: u8) -> Result<(), &'static str> {
        if level > 0 && *self.failing.lock().unwrap() == Some(output) {
            Err("relay refused")
        } else {
            Ok(())
        }
    }
}

pub type TestDebug = DebugOutputs<DebugBench>;

pub fn safe_debug_conditions() -> DebugConditions {
    let mut levels = WaterLevelSnapshot::dry();
    for role in [WaterLevelRole::SumpPump, WaterLevelRole::SumpReserve] {
        levels.sensors[role.index()].state = WaterLevelState::Wet;
    }

    DebugConditions {
        flood: Some(FloodProbes {
            reservoir: false,
            sump: false,
        }),
        levels: Some(levels),
        floats: FloatConditions::default(),
        tank_celsius: Some(25.0),
        sump_celsius: Some(25.0),
        cutoff_celsius: 30.0,
        ph: Some(7.0),
        ph_floor: 6.4,
        system_drained: false,
    }
}

pub fn debug_service(bench: DebugBench) -> Arc<TestDebug> {
    let service = Arc::new(DebugOutputs::new(bench, DEBUG_LIMITS));
    service.observe(safe_debug_conditions());
    service
}

pub async fn start_debug(service: Arc<TestDebug>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    tokio::task::spawn_local(http::run_debug(
        listener,
        Arc::new(InMemoryTelemetryStore::new()),
        Arc::new(CalibrationService::new(
            calibration_defaults(),
            VolatileCalibrationStore::default(),
        )),
        service,
        config(),
    ));

    addr
}

pub async fn debug_put(addr: SocketAddr, path: &str, json: &str) -> String {
    raw(addr, &body("PUT", path, Some(TOKEN), json)).await
}
