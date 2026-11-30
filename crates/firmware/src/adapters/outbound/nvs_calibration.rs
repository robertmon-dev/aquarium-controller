#[cfg(target_os = "espidf")]
pub use hw::NvsCalibration;

#[cfg(target_os = "espidf")]
mod hw {
    use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
    use esp_idf_svc::sys::EspError;

    use aquarium_core::domain::calibration::ActiveCalibration;
    use aquarium_core::ports::outbound::{CalibrationPersistence, RecordError};
    use aquarium_core::protocol::settings_record::{
        decode_calibration, encode_calibration, legacy, legacy_calibration, CALIBRATION_RECORD_KEY,
    };

    use crate::adapters::outbound::nvs_blob::{classify, read_blob, replace_blob};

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

    fn write(nvs: &EspNvs<NvsDefault>, value: &ActiveCalibration) -> Result<(), &'static str> {
        let bytes = encode_calibration(value)?;

        replace_blob(nvs, CALIBRATION_RECORD_KEY, &bytes)
            .map_err(|_| "the calibration could not be written to NVS")
    }

    impl CalibrationPersistence for NvsCalibration {
        fn load(&self) -> Result<Option<ActiveCalibration>, RecordError> {
            let nvs = self
                .nvs
                .as_ref()
                .ok_or(RecordError::Unreadable("NVS is unavailable"))?;
            if let Some(blob) = read_blob(nvs, CALIBRATION_RECORD_KEY, MAX_RECORD_BYTES)
                .map_err(|error| classify(error, CALIBRATION_RECORD_KEY))?
            {
                return decode_calibration(&blob)
                    .map(Some)
                    .ok_or(RecordError::Damaged(
                        "the calibration record does not decode",
                    ));
            }

            let version = nvs
                .get_u8(legacy::CALIBRATION_VERSION)
                .map_err(|error| classify(error.into(), legacy::CALIBRATION_VERSION))?;
            let migrated = legacy_calibration(version, |key| {
                nvs.get_u32(key)
                    .map_err(|error| classify(error.into(), key))
            })?;
            if let Some(value) = &migrated {
                match write(nvs, value) {
                    Ok(()) => tracing::info!("calibration migrated to a single NVS record"),
                    Err(reason) => tracing::warn!(reason, "calibration not migrated"),
                }
            }

            Ok(migrated)
        }

        fn store(&self, value: &ActiveCalibration) -> Result<(), &'static str> {
            let nvs = self
                .nvs
                .as_ref()
                .ok_or("NVS is unavailable, the calibration cannot be saved")?;

            write(nvs, value)
        }
    }
}
