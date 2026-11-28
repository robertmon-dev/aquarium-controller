use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::time::Instant;

use aquarium_core::adapters::inbound::http;
use aquarium_core::adapters::outbound::memory::{InMemoryTelemetryStore, VolatileCalibrationStore};
use aquarium_core::application::co2::{Co2Observation, Co2Service};
use aquarium_core::application::CalibrationService;
use aquarium_core::domain::co2::{Co2Conditions, Co2Lockout, Co2Settings, PhLatch};
use aquarium_core::ports::outbound::Co2Persistence;

use super::{calibration_defaults, config, heaters, lighting, pumps, reservoir, sump_light};

pub const CO2_REFUSED: &str = "the CO2 store refused the write";

const OBSERVATION_VALID_FOR: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Co2Storage {
    settings: Mutex<Option<Co2Settings>>,
    lockout: Mutex<Option<Co2Lockout>>,
    fail_writes: AtomicBool,
}

#[derive(Clone, Default)]
pub struct Co2Store(Arc<Co2Storage>);

impl Co2Store {
    pub fn with_lockout(lockout: Co2Lockout) -> Self {
        let store = Self::default();
        *store.0.lockout.lock().unwrap() = Some(lockout);
        store
    }

    pub fn fail_writes(&self, fail: bool) {
        self.0.fail_writes.store(fail, Ordering::SeqCst);
    }

    fn check(&self) -> Result<(), &'static str> {
        if self.0.fail_writes.load(Ordering::SeqCst) {
            Err(CO2_REFUSED)
        } else {
            Ok(())
        }
    }
}

impl Co2Persistence for Co2Store {
    fn load_settings(&self) -> Result<Option<Co2Settings>, &'static str> {
        Ok(*self.0.settings.lock().unwrap())
    }

    fn store_settings(&self, value: &Co2Settings) -> Result<(), &'static str> {
        self.check()?;
        *self.0.settings.lock().unwrap() = Some(*value);
        Ok(())
    }

    fn load_lockout(&self) -> Result<Option<Co2Lockout>, &'static str> {
        Ok(*self.0.lockout.lock().unwrap())
    }

    fn store_lockout(&self, value: &Co2Lockout) -> Result<(), &'static str> {
        self.check()?;
        *self.0.lockout.lock().unwrap() = Some(*value);
        Ok(())
    }
}

pub type TestCo2 = Co2Service<Co2Store>;

pub fn co2_with(store: Co2Store) -> Arc<TestCo2> {
    Arc::new(Co2Service::new(Co2Settings::DEFAULT, store))
}

pub fn co2() -> Arc<TestCo2> {
    co2_with(Co2Store::default())
}

pub fn latched() -> Co2Lockout {
    Co2Lockout {
        manual_lock: false,
        ph_latch: Some(PhLatch {
            tripped_at_epoch_s: Some(1_750_000_000),
            ph: 6.2,
        }),
    }
}

pub fn ready_conditions(ph: f32) -> Co2Conditions {
    Co2Conditions {
        ph: Some(ph),
        pumps_supervised: true,
        return_on: true,
        flood_known: true,
        snapshot_fresh: true,
        ..Co2Conditions::STALE
    }
}

pub fn observe_conditions(co2: &TestCo2, conditions: Co2Conditions) {
    let now = Instant::now();
    let valid_until = Some(now + OBSERVATION_VALID_FOR);

    co2.observe(
        Co2Observation {
            conditions,
            snapshot_valid_until: valid_until,
            ph_valid_until: valid_until,
        },
        now,
        None,
    );
}

pub fn observe_ready(co2: &TestCo2, ph: f32) {
    observe_conditions(co2, ready_conditions(ph));
}

pub async fn start_with_co2(co2: Arc<TestCo2>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    tokio::task::spawn_local(http::run(
        listener,
        Arc::new(InMemoryTelemetryStore::new()),
        lighting(),
        Arc::new(CalibrationService::new(
            calibration_defaults(),
            VolatileCalibrationStore,
        )),
        heaters(),
        pumps(),
        reservoir(),
        sump_light(),
        co2,
        config(),
    ));

    addr
}
