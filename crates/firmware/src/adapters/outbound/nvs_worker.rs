use std::collections::BTreeMap;
use std::sync::mpsc::{sync_channel, SyncSender};

use esp_idf_hal::task::thread::MallocCap;
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
use esp_idf_svc::sys::{EspError, ESP_ERR_INVALID_STATE};

use crate::infrastructure::worker::spawn_worker;

type Handles = BTreeMap<&'static str, EspNvs<NvsDefault>>;
type Job = Box<dyn FnOnce(&mut Handles) + Send>;

#[derive(Clone)]
pub struct NvsWorker {
    jobs: SyncSender<Job>,
    partition: EspDefaultNvsPartition,
}

pub struct NvsNamespace {
    worker: NvsWorker,
    name: &'static str,
}

fn unavailable() -> EspError {
    EspError::from_infallible::<ESP_ERR_INVALID_STATE>()
}

impl NvsWorker {
    pub fn spawn(partition: EspDefaultNvsPartition) -> anyhow::Result<Self> {
        let (jobs, queue) = sync_channel::<Job>(1);
        spawn_worker(c"nvs", MallocCap::Internal, 16 * 1024, move || {
            let mut handles = Handles::new();
            while let Ok(job) = queue.recv() {
                job(&mut handles);
            }
        })?;
        Ok(Self { jobs, partition })
    }

    fn call<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Handles) -> T + Send + 'static,
    ) -> Result<T, EspError> {
        let (reply, result) = sync_channel(1);
        self.jobs
            .send(Box::new(move |handles| {
                let _ = reply.send(operation(handles));
            }))
            .map_err(|_| unavailable())?;
        result.recv().map_err(|_| unavailable())
    }

    pub fn open(self, name: &'static str) -> Result<NvsNamespace, EspError> {
        let partition = self.partition.clone();
        self.call(move |handles| -> Result<(), EspError> {
            if let std::collections::btree_map::Entry::Vacant(slot) = handles.entry(name) {
                slot.insert(EspNvs::new(partition, name, true)?);
            }
            Ok(())
        })??;
        Ok(NvsNamespace { worker: self, name })
    }
}

impl NvsNamespace {
    pub(super) fn call<T, E>(
        &self,
        operation: impl FnOnce(&EspNvs<NvsDefault>) -> Result<T, E> + Send + 'static,
    ) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<EspError> + Send + 'static,
    {
        let name = self.name;
        self.worker
            .call(move |handles| operation(handles.get(name).ok_or_else(unavailable)?))?
    }

    pub(super) fn remove(&self, key: &'static str) -> Result<bool, EspError> {
        self.call(move |nvs| nvs.remove(key))
    }

    pub(super) fn get_u32(&self, key: &str) -> Result<Option<u32>, EspError> {
        let key = key.to_owned();
        self.call(move |nvs| nvs.get_u32(&key))
    }

    pub(super) fn get_u8(&self, key: &'static str) -> Result<Option<u8>, EspError> {
        self.call(move |nvs| nvs.get_u8(key))
    }
}
