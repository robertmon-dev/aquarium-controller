#[cfg(target_os = "espidf")]
pub use hw::NvsPumpStore;

#[cfg(target_os = "espidf")]
mod hw {
    use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
    use esp_idf_svc::sys::EspError;

    use aquarium_core::ports::outbound::{PumpRecord, PumpStore, RecordError};

    use crate::adapters::outbound::nvs_blob::{classify, read_blob, replace_blob};

    const NAMESPACE: &str = "aquarium";
    const MAX_BLOB_BYTES: usize = 2048;

    pub struct NvsPumpStore {
        nvs: EspNvs<NvsDefault>,
    }

    impl NvsPumpStore {
        pub fn new(partition: EspDefaultNvsPartition) -> Result<Self, EspError> {
            Ok(Self {
                nvs: EspNvs::new(partition, NAMESPACE, true)?,
            })
        }
    }

    impl PumpStore for NvsPumpStore {
        fn load(&self, record: PumpRecord) -> Result<Option<Vec<u8>>, RecordError> {
            read_blob(&self.nvs, record.key(), MAX_BLOB_BYTES)
                .map_err(|error| classify(error, record.key()))
        }

        fn store(&self, record: PumpRecord, bytes: &[u8]) -> Result<(), &'static str> {
            if bytes.len() > MAX_BLOB_BYTES {
                return Err("the pump record exceeds the NVS blob limit");
            }

            replace_blob(&self.nvs, record.key(), bytes)
                .map_err(|_| "the pump record could not be written to NVS")
        }

        fn erase(&self, record: PumpRecord) -> Result<(), &'static str> {
            self.nvs
                .remove(record.key())
                .map(|_| ())
                .map_err(|_| "the pump record could not be erased from NVS")
        }
    }
}
