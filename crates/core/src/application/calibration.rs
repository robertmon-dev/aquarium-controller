use std::sync::{Arc, Mutex};

use crate::application::stored_record::StoredRecord;
use crate::domain::calibration::{Calibration, CalibrationPatch};
use crate::ports::inbound::{CalibrationControl, CalibrationError};
use crate::ports::outbound::{CalibrationPersistence, CalibrationSource};

pub struct CalibrationService<P> {
    state: Mutex<StoredRecord<Calibration>>,
    persistence: P,
}

impl<P: CalibrationPersistence> CalibrationService<P> {
    pub fn new(defaults: Calibration, persistence: P) -> Self {
        let restored = StoredRecord::restore(persistence.load(), defaults, defaults);

        Self {
            state: Mutex::new(restored),
            persistence,
        }
    }
}

impl<P: CalibrationPersistence> CalibrationControl for CalibrationService<P> {
    fn current(&self) -> Calibration {
        **self.state.lock().expect("calibration mutex poisoned")
    }

    fn apply(&self, patch: CalibrationPatch) -> Result<Calibration, CalibrationError> {
        let mut state = self.state.lock().expect("calibration mutex poisoned");
        state.patch(
            || self.persistence.load(),
            |current| patch.merge_onto(*current),
            |next| next.validate().map_err(CalibrationError::Invalid),
            |next| {
                self.persistence
                    .store(next)
                    .map_err(CalibrationError::NotPersisted)
            },
        )?;
        Ok(**state)
    }
}

impl<P: CalibrationPersistence> CalibrationSource for CalibrationService<P> {
    fn calibration(&self) -> Calibration {
        self.current()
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
    fn calibration(&self) -> Calibration {
        self.as_ref().current()
    }
}

#[cfg(test)]
mod tests;
