use std::sync::{Arc, Mutex, MutexGuard};

use crate::domain::co2::{Co2Lockout, Co2Settings};
use crate::ports::outbound::{Co2Persistence, RecordError};

#[derive(Debug, Default)]
struct Records {
    settings: Option<Co2Settings>,
    lockout: Option<Co2Lockout>,
    failing_reads: bool,
    failing_settings_reads: bool,
    failing_lockout_reads: bool,
    damaged_settings: bool,
    damaged_lockout: bool,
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

    pub fn fail_lockout_reads(&self, failing: bool) {
        self.records().failing_lockout_reads = failing;
    }

    pub fn damage_settings(&self, damaged: bool) {
        self.records().damaged_settings = damaged;
    }

    pub fn damage_lockout(&self, damaged: bool) {
        self.records().damaged_lockout = damaged;
    }

    pub fn fail_writes(&self, failing: bool) {
        self.records().failing_writes = failing;
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().expect("CO2 store mutex poisoned")
    }
}

impl Co2Persistence for VolatileCo2Store {
    fn load_settings(&self) -> Result<Option<Co2Settings>, RecordError> {
        let records = self.records();

        if records.failing_reads || records.failing_settings_reads {
            return Err(RecordError::Unreadable("volatile CO2 store: read failed"));
        }

        if records.damaged_settings {
            return Err(RecordError::Damaged("volatile CO2 store: record damaged"));
        }

        Ok(records.settings)
    }

    fn store_settings(&self, value: &Co2Settings) -> Result<(), &'static str> {
        let mut records = self.records();

        if records.failing_writes {
            return Err("volatile CO2 store: write failed");
        }

        records.settings = Some(*value);
        records.damaged_settings = false;
        Ok(())
    }

    fn load_lockout(&self) -> Result<Option<Co2Lockout>, RecordError> {
        let records = self.records();

        if records.failing_reads || records.failing_lockout_reads {
            return Err(RecordError::Unreadable("volatile CO2 store: read failed"));
        }

        if records.damaged_lockout {
            return Err(RecordError::Damaged("volatile CO2 store: record damaged"));
        }

        Ok(records.lockout)
    }

    fn store_lockout(&self, value: &Co2Lockout) -> Result<(), &'static str> {
        let mut records = self.records();

        if records.failing_writes {
            return Err("volatile CO2 store: write failed");
        }

        records.lockout = Some(*value);
        records.damaged_lockout = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
