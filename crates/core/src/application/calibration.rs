use std::sync::{Arc, Mutex, MutexGuard};

use tokio::time::Instant;

use crate::application::drained::DrainedFeed;
use crate::application::stored_record::StoredRecord;
use crate::domain::calibration::{ActiveCalibration, Calibration, CalibrationPatch};
use crate::domain::storage::{RecordFault, StorageFault};
use crate::ports::inbound::{CalibrationControl, CalibrationError};
use crate::ports::outbound::StorageFaultSource;
use crate::ports::outbound::{CalibrationPersistence, CalibrationSource, RecordError};
use crate::protocol::settings_record::CALIBRATION_RECORD_KEY;

pub struct CalibrationService<P> {
    state: Mutex<StoredRecord<ActiveCalibration>>,
    persistence: P,
    drained: DrainedFeed,
}

impl<P: CalibrationPersistence> CalibrationService<P> {
    pub fn new(defaults: Calibration, persistence: P) -> Self {
        let restored = StoredRecord::restore(
            load_valid(&persistence),
            ActiveCalibration::trusted(defaults),
            ActiveCalibration {
                value: defaults,
                ph_trusted: false,
                tds_trusted: false,
            },
        );
        if let Some(fault) = restored.fault() {
            tracing::error!(
                ?fault,
                "calibration not loaded, pH and TDS readings unavailable"
            );
        }

        Self {
            state: Mutex::new(restored),
            persistence,
            drained: DrainedFeed::default(),
        }
    }

    pub fn with_drained(mut self, drained: DrainedFeed) -> Self {
        self.drained = drained;
        self
    }

    pub fn storage_faults(&self) -> Vec<StorageFault> {
        let state = self.lock();
        if state.ph_trusted && state.tds_trusted {
            return Vec::new();
        }

        vec![StorageFault {
            record: CALIBRATION_RECORD_KEY,
            fault: state.fault().unwrap_or(RecordFault::Damaged),
        }]
    }

    fn active(&self) -> ActiveCalibration {
        let mut state = self.lock();
        state.reread(Instant::now(), || load_valid(&self.persistence));
        **state
    }

    fn lock(&self) -> MutexGuard<'_, StoredRecord<ActiveCalibration>> {
        self.state.lock().expect("calibration mutex poisoned")
    }
}

fn load_valid<P: CalibrationPersistence>(
    persistence: &P,
) -> Result<Option<ActiveCalibration>, RecordError> {
    let loaded = persistence.load()?;
    if let Some(calibration) = loaded {
        calibration.value.validate().map_err(RecordError::Damaged)?;
    }
    Ok(loaded)
}

impl<P: CalibrationPersistence> StorageFaultSource for CalibrationService<P> {
    fn storage_faults(&self) -> Vec<StorageFault> {
        Self::storage_faults(self)
    }
}

impl<P: CalibrationPersistence> CalibrationControl for CalibrationService<P> {
    fn current(&self) -> Calibration {
        self.active().value
    }

    fn apply(&self, patch: CalibrationPatch) -> Result<Calibration, CalibrationError> {
        if self.drained.get() {
            return Err(CalibrationError::SystemDrained);
        }

        let mut state = self.lock();
        state.patch(
            || load_valid(&self.persistence),
            |current| ActiveCalibration {
                value: patch.merge_onto(current.value),
                ph_trusted: current.ph_trusted || patch.ph.is_some(),
                tds_trusted: current.tds_trusted || patch.tds_factor.is_some(),
            },
            |next| next.value.validate().map_err(CalibrationError::Invalid),
            |next| {
                self.persistence
                    .store(next)
                    .map_err(CalibrationError::NotPersisted)
            },
        )?;
        Ok(state.value)
    }
}

impl<P: CalibrationPersistence> CalibrationSource for CalibrationService<P> {
    fn calibration(&self) -> ActiveCalibration {
        self.active()
    }
}

impl<P: CalibrationPersistence> CalibrationControl for Arc<CalibrationService<P>> {
    fn current(&self) -> Calibration {
        self.as_ref().current()
    }

    fn apply(&self, patch: CalibrationPatch) -> Result<Calibration, CalibrationError> {
        self.as_ref().apply(patch)
    }
}

impl<P: CalibrationPersistence> CalibrationSource for Arc<CalibrationService<P>> {
    fn calibration(&self) -> ActiveCalibration {
        self.as_ref().calibration()
    }
}

#[cfg(test)]
mod tests;
