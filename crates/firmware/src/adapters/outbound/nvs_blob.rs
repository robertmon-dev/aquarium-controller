#[cfg(target_os = "espidf")]
pub use hw::{classify, from_restored, read_blob, replace_blob, BlobReadError};

#[cfg(target_os = "espidf")]
mod hw {
    use std::ffi::CString;

    use super::super::nvs_worker::NvsNamespace;
    use esp_idf_svc::handle::RawHandle;
    use esp_idf_svc::sys::{esp, nvs_commit, nvs_set_blob, EspError, ESP_ERR_INVALID_ARG};

    use aquarium_core::ports::outbound::RecordError;
    use aquarium_core::protocol::settings_record::Restored;

    pub fn replace_blob(nvs: &NvsNamespace, key: &str, bytes: &[u8]) -> Result<(), EspError> {
        let key =
            CString::new(key).map_err(|_| EspError::from_infallible::<ESP_ERR_INVALID_ARG>())?;
        let bytes = bytes.to_owned();
        nvs.call(move |nvs| {
            let handle = nvs.handle();

            esp!(unsafe {
                nvs_set_blob(handle, key.as_ptr(), bytes.as_ptr().cast(), bytes.len())
            })?;
            esp!(unsafe { nvs_commit(handle) })
        })
    }

    #[derive(Debug, thiserror::Error)]
    pub enum BlobReadError {
        #[error("NVS blob exceeds the record size limit")]
        TooLarge,
        #[error(transparent)]
        Read(#[from] EspError),
    }

    pub fn read_blob(
        nvs: &NvsNamespace,
        key: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, BlobReadError> {
        let key = key.to_owned();
        nvs.call(move |nvs| {
            let Some(length) = nvs.blob_len(&key)? else {
                return Ok(None);
            };

            if length > max_bytes {
                return Err(BlobReadError::TooLarge);
            }

            let mut buffer = vec![0_u8; length];

            Ok(nvs.get_blob(&key, &mut buffer)?.map(<[u8]>::to_vec))
        })
    }

    pub fn classify(error: BlobReadError, key: &str) -> RecordError {
        match error {
            BlobReadError::TooLarge => {
                RecordError::Damaged("the NVS record exceeds its size limit")
            }
            BlobReadError::Read(error) => {
                tracing::warn!(%error, key, "NVS record unreadable");
                RecordError::Unreadable("the NVS record could not be read")
            }
        }
    }

    pub fn from_restored<T>(restored: Restored<T>) -> Result<Option<T>, RecordError> {
        match restored {
            Restored::Current(value) | Restored::Migrated(value) => Ok(Some(value)),
            Restored::Missing => Ok(None),
            Restored::Damaged => Err(RecordError::Damaged("the NVS record does not decode")),
        }
    }
}
