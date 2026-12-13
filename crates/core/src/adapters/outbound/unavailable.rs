use crate::ports::outbound::{PumpRecord, PumpStore, RecordError, ReservoirRecord, ReservoirStore};

pub struct UnavailablePumpStore {
    pub flood_enabled: bool,
}

impl PumpStore for UnavailablePumpStore {
    fn load_flood_alarm(&self) -> Result<Option<Vec<u8>>, RecordError> {
        if self.flood_enabled {
            Err(RecordError::Unreadable("NVS unavailable"))
        } else {
            Ok(None)
        }
    }

    fn load(&self, record: PumpRecord) -> Result<Option<Vec<u8>>, RecordError> {
        match record {
            PumpRecord::Checkpoint => Err(RecordError::Unreadable("NVS unavailable")),
            PumpRecord::Drained => {
                tracing::error!(
                    "NVS unavailable, the drained flag cannot be read and is assumed false"
                );
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn store(&self, _record: PumpRecord, _bytes: &[u8]) -> Result<(), &'static str> {
        Err("NVS is unavailable, the pump record cannot be saved")
    }

    fn erase(&self, _record: PumpRecord) -> Result<(), &'static str> {
        Err("NVS is unavailable, the pump record cannot be erased")
    }
}

pub struct UnavailableReservoirStore;

impl ReservoirStore for UnavailableReservoirStore {
    fn load(&self, _record: ReservoirRecord) -> Result<Option<Vec<u8>>, RecordError> {
        Ok(None)
    }

    fn store(&self, _record: ReservoirRecord, _bytes: &[u8]) -> Result<(), &'static str> {
        Err("NVS is unavailable, the barrel record cannot be saved")
    }

    fn erase(&self, _record: ReservoirRecord) -> Result<(), &'static str> {
        Err("NVS is unavailable, the barrel record cannot be erased")
    }
}

#[cfg(test)]
mod tests;
