#[cfg(target_os = "espidf")]
pub use hw::NvsCalibration;

#[cfg(target_os = "espidf")]
mod hw {
    use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
    use esp_idf_svc::sys::EspError;

    use aquarium_core::domain::calibration::Calibration;
    use aquarium_core::ports::outbound::{CalibrationPersistence, RecordError};
    use aquarium_core::protocol::settings_record::{
        decode_calibration, encode_calibration, legacy, legacy_calibration, restore, Restored,
        CALIBRATION_RECORD_KEY,
    };

    use crate::adapters::outbound::nvs_blob::{classify, from_restored, read_blob, replace_blob};

    const NAMESPACE: &str = "aquarium";
    const MAX_RECORD_BYTES: usize = 512;

    pub struct NvsCalibration {
        nvs: Option<EspNvs<NvsDefault>>,
    }

    impl NvsCalibration {
        pub fn new(partition: Option<EspDefaultNvsPartition>) -> Result<Self, EspError> {
            Ok(Self {
                nvs: partition
                    .map(|partition| EspNvs::new(partition, NAMESPACE, true))
                    .transpose()?,
            })
        }
    }

    fn write(nvs: &EspNvs<NvsDefault>, value: &Calibration) -> Result<(), &'static str> {
        let bytes = encode_calibration(value)?;

        replace_blob(nvs, CALIBRATION_RECORD_KEY, &bytes)
            .map_err(|_| "the calibration could not be written to NVS")
    }

    impl CalibrationPersistence for NvsCalibration {
        fn load(&self) -> Result<Option<Calibration>, RecordError> {
            let nvs = self
                .nvs
                .as_ref()
                .ok_or(RecordError::Unreadable("NVS is unavailable"))?;
            let blob = read_blob(nvs, CALIBRATION_RECORD_KEY, MAX_RECORD_BYTES)
                .map_err(|error| classify(error, CALIBRATION_RECORD_KEY))?;

            let legacy_layout = || {
                legacy_calibration(
                    nvs.get_u8(legacy::CALIBRATION_VERSION).ok().flatten(),
                    |key| nvs.get_u32(key).ok().flatten(),
                )
            };

            let restored = restore(blob.as_deref(), decode_calibration, legacy_layout);
            if let Restored::Migrated(value) = &restored {
                match write(nvs, value) {
                    Ok(()) => tracing::info!("calibration migrated to a single NVS record"),
                    Err(reason) => tracing::warn!(reason, "calibration not migrated"),
                }
            }

            from_restored(restored)
        }

        fn store(&self, value: &Calibration) -> Result<(), &'static str> {
            let nvs = self
                .nvs
                .as_ref()
                .ok_or("NVS is unavailable, the calibration cannot be saved")?;

            write(nvs, value)
        }
    }
}
