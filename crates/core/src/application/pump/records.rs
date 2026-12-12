pub(super) mod checkpoint;
pub(super) mod drained;
pub(super) mod history;
pub(super) mod hold;
pub(super) mod overrides;
pub(super) mod runtime;
pub(super) mod settings;

use std::sync::MutexGuard;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Deserialize;
use tokio::time::Instant;

use super::service::{started_before_boot, PumpService};
use super::state::State;
use crate::application::stored_record::RecordStatus;
use crate::domain::storage::StorageFault;
use crate::ports::outbound::{Clock, PumpRecord, PumpStore};

const TRACKED: [PumpRecord; 7] = [
    PumpRecord::Settings,
    PumpRecord::Overrides,
    PumpRecord::Checkpoint,
    PumpRecord::Runtime,
    PumpRecord::LastOperations,
    PumpRecord::ReturnHold,
    PumpRecord::Drained,
];

const PASS_RETRY: Duration = Duration::from_secs(10);

pub(super) struct PumpRecords {
    status: [RecordStatus; PumpRecord::COUNT],
    retried_at: Option<Instant>,
}

impl Default for PumpRecords {
    fn default() -> Self {
        Self {
            status: [RecordStatus::Stored; PumpRecord::COUNT],
            retried_at: None,
        }
    }
}

impl PumpRecords {
    pub(super) fn get(&self, record: PumpRecord) -> RecordStatus {
        self.status[record.index()]
    }

    pub(super) fn set(&mut self, record: PumpRecord, status: RecordStatus) {
        self.status[record.index()] = status;
    }

    pub(super) fn unread(&self) -> impl Iterator<Item = PumpRecord> + '_ {
        TRACKED
            .into_iter()
            .filter(|record| self.get(*record) == RecordStatus::Unread)
    }

    pub(super) fn faults(&self) -> Vec<StorageFault> {
        TRACKED
            .into_iter()
            .filter_map(|record| {
                self.get(record).fault().map(|fault| StorageFault {
                    record: record.key(),
                    fault,
                })
            })
            .collect()
    }

    fn take_pass_retry(&mut self, now: Instant) -> bool {
        let due = self
            .retried_at
            .is_none_or(|at| now.saturating_duration_since(at) >= PASS_RETRY);
        if due {
            self.retried_at = Some(now);
        }
        due
    }
}

pub(super) trait Codec {
    const RECORD: PumpRecord;
    type Stored: DeserializeOwned;

    fn accept(_stored: &Self::Stored) -> bool {
        true
    }

    fn prepare_recovery(
        _store: &impl PumpStore,
        _stored: &Option<Self::Stored>,
    ) -> Result<(), &'static str> {
        Ok(())
    }

    fn restore(state: &mut State, stored: Option<Self::Stored>, status: RecordStatus);

    fn merge(state: &mut State, stored: Option<Self::Stored>, epoch: Option<u64>);
}

pub(super) fn read<C: Codec, S: PumpStore>(store: &S) -> (Option<C::Stored>, RecordStatus) {
    match store.load(C::RECORD) {
        Ok(None) => (None, RecordStatus::Stored),
        Ok(Some(bytes)) => match serde_json::from_slice::<C::Stored>(&bytes) {
            Ok(stored) if C::accept(&stored) => (Some(stored), RecordStatus::Stored),
            _ => (None, RecordStatus::Damaged),
        },
        Err(error) => (None, RecordStatus::from_error(error)),
    }
}

pub(super) fn load<C: Codec, S: PumpStore>(
    store: &S,
    records: &mut PumpRecords,
    state: &mut State,
) {
    let (stored, status) = read::<C, S>(store);
    if let Some(fault) = status.fault() {
        tracing::error!(record = C::RECORD.key(), ?fault, "pump record not loaded");
    }
    records.set(C::RECORD, status);
    C::restore(state, stored, status);
}

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub(super) fn recover_on_pass(&self, state: &mut State) {
        let due = {
            let mut records = self.records();
            records.unread().next().is_some() && records.take_pass_retry(Instant::now())
        };

        if due {
            self.recover(state);
        }
    }

    pub(super) fn recover(&self, state: &mut State) {
        let unread: Vec<PumpRecord> = self.records().unread().collect();

        for record in unread {
            match record {
                PumpRecord::Settings => self.recover_one::<settings::Settings>(state),
                PumpRecord::Overrides => self.recover_one::<overrides::Overrides>(state),
                PumpRecord::Checkpoint => self.recover_one::<checkpoint::Checkpoint>(state),
                PumpRecord::Runtime => self.recover_one::<runtime::Runtime>(state),
                PumpRecord::LastOperations => self.recover_one::<history::History>(state),
                PumpRecord::ReturnHold => self.recover_one::<hold::Hold>(state),
                PumpRecord::Drained => self.recover_one::<drained::Drained>(state),
                PumpRecord::Flood => {}
            }
        }
    }

    fn recover_one<K: Codec>(&self, state: &mut State) {
        let (stored, status) = read::<K, S>(&self.store);

        match status {
            RecordStatus::Unread => return,
            RecordStatus::Damaged => {
                tracing::error!(
                    record = K::RECORD.key(),
                    "pump record damaged, the next write replaces it"
                );
            }
            RecordStatus::Stored => {
                if let Err(reason) = K::prepare_recovery(&self.store, &stored) {
                    tracing::error!(
                        record = K::RECORD.key(),
                        reason,
                        "pump record recovery will be retried"
                    );
                    return;
                }
                tracing::info!(record = K::RECORD.key(), "pump record read back");
                K::merge(state, stored, self.clock.epoch_seconds());
                if matches!(
                    K::RECORD,
                    PumpRecord::Checkpoint | PumpRecord::LastOperations
                ) {
                    let recorded = started_before_boot(state);
                    for (known, recorded) in state.started_before_boot.iter_mut().zip(recorded) {
                        *known = (*known).max(recorded);
                    }
                }
            }
        }

        self.records().set(K::RECORD, status);
        self.notify.notify_one();
    }

    pub(super) fn records(&self) -> MutexGuard<'_, PumpRecords> {
        self.records.lock().expect("pump records mutex poisoned")
    }
}

fn entry<T: DeserializeOwned>(record: PumpRecord, value: &serde_json::Value) -> Option<T> {
    match Option::<T>::deserialize(value) {
        Ok(entry) => entry,
        Err(_) => {
            tracing::warn!(
                record = record.key(),
                "stored pump entry is unreadable, dropping it"
            );
            None
        }
    }
}

#[cfg(test)]
mod boot_tests;
#[cfg(test)]
mod recover_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod write_tests;
