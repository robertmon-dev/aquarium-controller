#[cfg(target_os = "espidf")]
pub use hw::PumpStorage;

#[cfg(target_os = "espidf")]
mod hw {
    use aquarium_core::ports::outbound::{PumpRecord, PumpStore, RecordError};

    use crate::adapters::outbound::nvs_pump::NvsPumpStore;

    pub enum PumpStorage {
        Nvs(NvsPumpStore),
        Unavailable { flood_enabled: bool },
    }

    impl PumpStore for PumpStorage {
        fn load_flood_alarm(&self) -> Result<Option<Vec<u8>>, RecordError> {
            match self {
                Self::Nvs(store) => store.load_flood_alarm(),
                Self::Unavailable {
                    flood_enabled: true,
                } => Err(RecordError::Unreadable("NVS unavailable")),
                Self::Unavailable {
                    flood_enabled: false,
                } => Ok(None),
            }
        }

        fn load(&self, record: PumpRecord) -> Result<Option<Vec<u8>>, RecordError> {
            match self {
                Self::Nvs(store) => store.load(record),
                Self::Unavailable { .. } => Err(RecordError::Unreadable("NVS unavailable")),
            }
        }

        fn store(&self, record: PumpRecord, bytes: &[u8]) -> Result<(), &'static str> {
            match self {
                Self::Nvs(store) => store.store(record, bytes),
                Self::Unavailable { .. } => {
                    Err("NVS is unavailable, the pump record cannot be saved")
                }
            }
        }

        fn erase(&self, record: PumpRecord) -> Result<(), &'static str> {
            match self {
                Self::Nvs(store) => store.erase(record),
                Self::Unavailable { .. } => {
                    Err("NVS is unavailable, the pump record cannot be erased")
                }
            }
        }
    }
}
