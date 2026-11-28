use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use aquarium_core::application::co2::Co2Service;
use aquarium_core::domain::co2::{Co2Lockout, Co2Settings};
use aquarium_core::ports::outbound::Co2Persistence;

pub const CO2_REFUSED: &str = "the CO2 store refused the write";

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
