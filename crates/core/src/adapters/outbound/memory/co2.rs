use std::sync::{Arc, Mutex, MutexGuard};

use crate::domain::co2::{Co2Lockout, Co2Settings};
use crate::ports::outbound::Co2Persistence;

#[derive(Debug, Default)]
struct Records {
    settings: Option<Co2Settings>,
    lockout: Option<Co2Lockout>,
    failing_reads: bool,
    failing_settings_reads: bool,
    failing_writes: bool,
}

#[derive(Debug, Clone, Default)]
pub struct VolatileCo2Store {
    records: Arc<Mutex<Records>>,
}

impl VolatileCo2Store {
    pub fn settings(&self) -> Option<Co2Settings> {
        self.records().settings
    }

    pub fn lockout(&self) -> Option<Co2Lockout> {
        self.records().lockout
    }

    pub fn put_settings(&self, value: Co2Settings) {
        self.records().settings = Some(value);
    }

    pub fn put_lockout(&self, value: Co2Lockout) {
        self.records().lockout = Some(value);
    }

    pub fn fail_reads(&self, failing: bool) {
        self.records().failing_reads = failing;
    }

    pub fn fail_settings_reads(&self, failing: bool) {
        self.records().failing_settings_reads = failing;
    }

    pub fn fail_writes(&self, failing: bool) {
        self.records().failing_writes = failing;
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().expect("CO2 store mutex poisoned")
    }
}

impl Co2Persistence for VolatileCo2Store {
    fn load_settings(&self) -> Result<Option<Co2Settings>, &'static str> {
        let records = self.records();

        if records.failing_reads || records.failing_settings_reads {
            return Err("volatile CO2 store: read failed");
        }

        Ok(records.settings)
    }

    fn store_settings(&self, value: &Co2Settings) -> Result<(), &'static str> {
        let mut records = self.records();

        if records.failing_writes {
            return Err("volatile CO2 store: write failed");
        }

        records.settings = Some(*value);
        Ok(())
    }

    fn load_lockout(&self) -> Result<Option<Co2Lockout>, &'static str> {
        let records = self.records();

        if records.failing_reads {
            return Err("volatile CO2 store: read failed");
        }

        Ok(records.lockout)
    }

    fn store_lockout(&self, value: &Co2Lockout) -> Result<(), &'static str> {
        let mut records = self.records();

        if records.failing_writes {
            return Err("volatile CO2 store: write failed");
        }

        records.lockout = Some(*value);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
