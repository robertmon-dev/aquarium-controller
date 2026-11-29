#[cfg(target_os = "espidf")]
pub use hw::NvsCo2Store;

#[cfg(target_os = "espidf")]
mod hw {
    use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};

    use aquarium_core::domain::co2::{Co2Lockout, Co2Settings};
    use aquarium_core::ports::outbound::{Co2Persistence, Co2RecordError};
    use aquarium_core::protocol::settings_record::{
        decode_co2_lockout, decode_co2_settings, encode_co2_lockout, encode_co2_settings,
        CO2_LOCKOUT_RECORD_KEY, CO2_SETTINGS_RECORD_KEY,
    };

    use crate::adapters::outbound::nvs_blob::{read_blob, replace_blob, BlobReadError};

    const NAMESPACE: &str = "aquarium";
    const MAX_RECORD_BYTES: usize = 512;

    pub struct NvsCo2Store {
        nvs: Option<EspNvs<NvsDefault>>,
    }

    impl NvsCo2Store {
        pub fn new(partition: Option<EspDefaultNvsPartition>) -> Self {
            Self {
                nvs: partition.and_then(|partition| {
                    EspNvs::new(partition, NAMESPACE, true)
                        .map_err(|error| {
                            tracing::error!(
                                %error,
                                "CO2 NVS namespace unavailable, CO2 starts manually locked"
                            );
                        })
                        .ok()
                }),
            }
        }

        fn nvs(&self) -> Result<&EspNvs<NvsDefault>, &'static str> {
            self.nvs
                .as_ref()
                .ok_or("NVS is unavailable, the CO2 state cannot be read or saved")
        }

        fn read<T>(
            &self,
            key: &str,
            decode: impl FnOnce(&[u8]) -> Option<T>,
        ) -> Result<Option<T>, Co2RecordError> {
            let nvs = self.nvs().map_err(Co2RecordError::Unreadable)?;
            let blob = read_blob(nvs, key, MAX_RECORD_BYTES).map_err(|error| match error {
                BlobReadError::TooLarge => {
                    Co2RecordError::Damaged("the CO2 record exceeds the NVS size limit")
                }
                BlobReadError::Read(error) => {
                    tracing::warn!(%error, key, "CO2 record unreadable");
                    Co2RecordError::Unreadable("the CO2 record could not be read from NVS")
                }
            })?;

            blob.map(|bytes| {
                decode(bytes.as_slice())
                    .ok_or(Co2RecordError::Damaged("the CO2 record in NVS is damaged"))
            })
            .transpose()
        }

        fn write(&self, key: &str, bytes: &[u8]) -> Result<(), &'static str> {
            replace_blob(self.nvs()?, key, bytes)
                .map_err(|_| "the CO2 record could not be written to NVS")
        }
    }

    impl Co2Persistence for NvsCo2Store {
        fn load_settings(&self) -> Result<Option<Co2Settings>, &'static str> {
            self.read(CO2_SETTINGS_RECORD_KEY, decode_co2_settings)
                .map_err(
                    |(Co2RecordError::Unreadable(reason) | Co2RecordError::Damaged(reason))| reason,
                )
        }

        fn store_settings(&self, value: &Co2Settings) -> Result<(), &'static str> {
            self.write(CO2_SETTINGS_RECORD_KEY, &encode_co2_settings(value)?)
        }

        fn load_lockout(&self) -> Result<Option<Co2Lockout>, Co2RecordError> {
            self.read(CO2_LOCKOUT_RECORD_KEY, decode_co2_lockout)
        }

        fn store_lockout(&self, value: &Co2Lockout) -> Result<(), &'static str> {
            self.write(CO2_LOCKOUT_RECORD_KEY, &encode_co2_lockout(value)?)
        }
    }
}
