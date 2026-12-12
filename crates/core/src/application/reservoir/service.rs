use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::{mpsc, Notify};

use super::state::{Output, State};
use super::storage::{load_valid_settings, recover, stored_runtime_ms, write, SavedResult};
use super::timing::ReservoirTiming;
use crate::application::stored_record::{RecordStatus, StoredRecord};
use crate::domain::pump::Supervision;
use crate::domain::reservoir::{
    BarrelBatch, FillEvent, ReservoirBlocker, ReservoirChannel, ReservoirSettings,
};
use crate::domain::storage::StorageFault;
use crate::ports::outbound::{BarrelOffConfirmation, Clock, ReservoirRecord, ReservoirStore};
use crate::ports::outbound::{StorageFaultSource, Supervised};

pub struct ReservoirService<S, C> {
    pub(super) state: Mutex<State>,
    pub(super) store: S,
    pub(super) clock: C,
    pub(super) notify: Arc<Notify>,
    pub(super) events: Option<mpsc::UnboundedSender<FillEvent>>,
    pub(super) timing: ReservoirTiming,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Recorded {
    pub(super) changed: bool,
    pub(super) on_changed: bool,
}

impl<S: ReservoirStore, C: Clock> StorageFaultSource for ReservoirService<S, C> {
    fn storage_faults(&self) -> Vec<StorageFault> {
        Self::storage_faults(self)
    }
}

impl<S: ReservoirStore, C: Clock> Supervised for ReservoirService<S, C> {
    fn set_supervision(&self, supervision: Supervision) {
        Self::set_supervision(self, supervision);
    }
}

impl<S: ReservoirStore, C: Clock> ReservoirService<S, C> {
    pub fn new(
        defaults: ReservoirSettings,
        store: S,
        clock: C,
        events: Option<mpsc::UnboundedSender<FillEvent>>,
        timing: ReservoirTiming,
    ) -> Self {
        let settings = StoredRecord::restore(load_valid_settings(&store), defaults, defaults);
        if let Some(fault) = settings.fault() {
            tracing::error!(?fault, "barrel settings not loaded, using the defaults");
        }
        let state = State::new(settings, stored_runtime_ms(&store), recover(&store));
        let service = Self {
            state: Mutex::new(state),
            store,
            clock,
            notify: Arc::new(Notify::new()),
            events,
            timing,
        };
        service.persist_pending();
        service
    }

    pub fn set_supervision(&self, supervision: Supervision) {
        let changed = std::mem::replace(&mut self.lock().supervision, supervision) != supervision;
        if changed {
            tracing::info!(?supervision, "barrel supervision");
            self.notify.notify_one();
        }
    }

    pub fn change_signal(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }

    pub(super) fn next_override_expiry(&self) -> Option<tokio::time::Instant> {
        self.lock()
            .overrides
            .iter()
            .flatten()
            .filter_map(|slot| slot.until)
            .min()
    }

    pub(super) fn record(
        &self,
        channel: ReservoirChannel,
        on: bool,
        error: bool,
        blocked_by: Option<ReservoirBlocker>,
    ) -> Recorded {
        let next = Output {
            on,
            error,
            blocked_by,
        };
        let previous = std::mem::replace(&mut self.lock().outputs[channel.index()], next);
        Recorded {
            changed: previous != next,
            on_changed: previous.on != next.on,
        }
    }

    pub(super) fn persist_pending(&self) {
        let mut state = self.lock();
        self.flush_pending(&mut state);
    }

    pub fn storage_faults(&self) -> Vec<StorageFault> {
        let state = self.lock();
        [
            (ReservoirRecord::Settings, state.settings.fault()),
            (ReservoirRecord::Runtime, state.runtime_record.fault()),
        ]
        .into_iter()
        .filter_map(|(record, fault)| {
            Some(StorageFault {
                record: record.key(),
                fault: fault?,
            })
        })
        .collect()
    }

    pub(super) fn flush_runtime(&self) {
        let mut state = self.lock();
        if !self.recover_runtime(&mut state) {
            return;
        }
        let seconds = state.runtime_ms.map(|ms| ms / 1000);
        match write(&self.store, ReservoirRecord::Runtime, &seconds) {
            Ok(()) => state.runtime_record = RecordStatus::Stored,
            Err(reason) => tracing::warn!(reason, "barrel runtime not stored"),
        }
    }

    fn recover_runtime(&self, state: &mut State) -> bool {
        if state.runtime_record != RecordStatus::Unread {
            return true;
        }
        let (stored, status) = stored_runtime_ms(&self.store);
        if status == RecordStatus::Unread {
            return false;
        }
        for ((counted, stored), reset) in state
            .runtime_ms
            .iter_mut()
            .zip(stored)
            .zip(state.runtime_reset)
        {
            if !reset {
                *counted = counted.saturating_add(stored);
            }
        }
        state.runtime_record = status;
        true
    }

    pub(super) fn flush_pending(&self, state: &mut State) {
        if state.fault_pending && write(&self.store, ReservoirRecord::Fault, &state.fault).is_ok() {
            state.fault_pending = false;
            tracing::info!("barrel fault stored");
        }
        if state.last_pending {
            let saved = state.last.map(|record| SavedResult {
                cycle_id: state.cycle_id,
                record,
                auto_latched: Some(state.auto_latched),
                held_after_reboot: state.held_after_reboot,
            });
            match write(&self.store, ReservoirRecord::Last, &saved) {
                Ok(()) => state.last_pending = false,
                Err(reason) => tracing::warn!(reason, "barrel fill result not stored, retrying"),
            }
        }
        if state.invalidation_pending
            && !state.last_pending
            && !state.fault_pending
            && self.store.erase(ReservoirRecord::Running).is_ok()
        {
            state.invalidation_pending = false;
        }
        let events = std::mem::take(&mut state.events);
        if let Some(sender) = &self.events {
            for event in events {
                let _ = sender.send(event);
            }
        }
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("reservoir mutex poisoned")
    }
}

impl<S: ReservoirStore, C: Clock> BarrelOffConfirmation for ReservoirService<S, C> {
    fn inlets_confirmed_off(&self) -> bool {
        let state = self.lock();
        [
            ReservoirChannel::RoValve,
            ReservoirChannel::Booster,
            ReservoirChannel::TapValve,
        ]
        .iter()
        .all(|channel| state.outputs[channel.index()].confirmed_off())
    }

    fn mixer_confirmed_off(&self) -> bool {
        self.lock().outputs[ReservoirChannel::Mixer.index()].confirmed_off()
    }

    fn batch(&self) -> BarrelBatch {
        self.lock().batch()
    }
}

#[cfg(test)]
mod settings_record_tests;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod tests;
