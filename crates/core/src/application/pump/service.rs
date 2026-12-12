use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Notify};
use tokio::time::Instant;

use super::records::checkpoint::Checkpoint;
use super::records::drained::Drained;
use super::records::history::History;
use super::records::hold::Hold;
use super::records::overrides::Overrides;
use super::records::runtime::Runtime;
use super::records::settings::Settings;
use super::records::{load, PumpRecords};
use super::state::{Activity, State};
use crate::domain::pump::{
    self, LastOperations, OperationEvent, OperationKind, PumpId, PumpSettings, Supervision,
};
use crate::domain::storage::StorageFault;
use crate::domain::water::WaterLevelRole;
use crate::ports::outbound::{Clock, PumpRecord, PumpStore, RecordError};
use crate::ports::outbound::{StorageFaultSource, Supervised};

#[derive(Serialize, Deserialize)]
pub(super) struct FinishedOperation {
    pub(super) finished: LastOperations,
    pub(super) kind: OperationKind,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum StoredOperation {
    Active(pump::Checkpoint),
    Suspended { suspended: pump::Operation },
    Finished(FinishedOperation),
}

pub(super) fn started_before_boot(state: &State) -> [Option<u64>; 2] {
    let resuming = match &state.activity {
        Activity::Resuming(checkpoint) => Some(&checkpoint.operation),
        Activity::Suspended(operation) => Some(operation),
        _ => None,
    };

    [OperationKind::TopOff, OperationKind::WaterChange].map(|kind| {
        let resumed = resuming
            .filter(|operation| operation.plan.kind == kind)
            .and_then(|operation| operation.started_at);
        let recorded = match kind {
            OperationKind::TopOff => state.last.top_off,
            OperationKind::WaterChange => state.last.water_change,
            OperationKind::FullDrain => state.last.full_drain,
            OperationKind::FullFill => state.last.full_fill,
        }
        .and_then(|record| record.started_at);
        resumed.max(recorded)
    })
}

pub struct PumpService<S, C> {
    pub(super) state: Mutex<State>,
    pub(super) records: Mutex<PumpRecords>,
    pub(super) control_running: bool,
    pub(super) store: S,
    pub(super) clock: C,
    pub(super) notify: Arc<Notify>,
    pub(super) events: Option<mpsc::UnboundedSender<OperationEvent>>,
}

pub fn stored_flood_latch(store: &impl PumpStore) -> bool {
    store
        .load_flood_alarm()
        .map_err(RecordError::reason)
        .and_then(|record| match record {
            None => Ok(false),
            Some(bytes) => {
                serde_json::from_slice::<bool>(&bytes).map_err(|_| "invalid saved flood alarm")
            }
        })
        .unwrap_or_else(|reason| {
            tracing::error!(reason, "flood alarm state unreadable, holding pumps off");
            true
        })
}

impl<S: PumpStore, C: Clock> StorageFaultSource for PumpService<S, C> {
    fn storage_faults(&self) -> Vec<StorageFault> {
        Self::storage_faults(self)
    }
}

impl<S: PumpStore, C: Clock> Supervised for PumpService<S, C> {
    fn set_supervision(&self, supervision: Supervision) {
        Self::set_supervision(self, supervision);
    }
}

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub fn new(
        defaults: PumpSettings,
        store: S,
        clock: C,
        events: Option<mpsc::UnboundedSender<OperationEvent>>,
    ) -> Self {
        let flood_latched = stored_flood_latch(&store);
        Self::with_flood_latch(defaults, store, clock, events, flood_latched)
    }

    pub fn with_flood_latch(
        defaults: PumpSettings,
        store: S,
        clock: C,
        events: Option<mpsc::UnboundedSender<OperationEvent>>,
        flood_latched: bool,
    ) -> Self {
        let mut state = State::fresh(defaults, flood_latched);
        let mut records = PumpRecords::default();

        load::<Settings, S>(&store, &mut records, &mut state);
        load::<Overrides, S>(&store, &mut records, &mut state);
        load::<Runtime, S>(&store, &mut records, &mut state);
        load::<Hold, S>(&store, &mut records, &mut state);
        load::<Drained, S>(&store, &mut records, &mut state);
        load::<Checkpoint, S>(&store, &mut records, &mut state);
        load::<History, S>(&store, &mut records, &mut state);
        state.started_before_boot = started_before_boot(&state);

        Self {
            state: Mutex::new(state),
            records: Mutex::new(records),
            control_running: true,
            store,
            clock,
            notify: Arc::new(Notify::new()),
            events,
        }
    }

    pub fn with_control_running(mut self, running: bool) -> Self {
        self.control_running = running;
        self
    }

    pub fn set_supervision(&self, supervision: Supervision) {
        let changed = {
            let mut state = self.lock();
            std::mem::replace(&mut state.supervision, supervision) != supervision
        };

        if changed {
            match supervision {
                Supervision::Unavailable => {
                    tracing::error!("supervision unavailable, new drain and makeup runs refused");
                }
                _ => tracing::info!(?supervision, "supervision"),
            }
            self.notify.notify_one();
        }
    }

    pub fn storage_faults(&self) -> Vec<StorageFault> {
        self.records().faults()
    }

    pub fn refill_stop_sensor(&self) -> Option<WaterLevelRole> {
        self.lock().settings.refill_stop_sensor
    }

    pub fn change_signal(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }

    pub(super) fn reset_runtime_at(&self, id: PumpId, now: Instant) {
        let epoch = self.clock.epoch_seconds();

        {
            let mut state = self.lock();
            state.runtime_ms[id.index()] = 0;
            state.reset_at[id.index()] = epoch;
            state.reset_instant[id.index()] = Some(now);
            state.runtime_reset[id.index()] = true;
            self.persist(PumpRecord::Runtime, &state.runtime());
        }

        self.notify.notify_one();
    }

    pub fn report_circulation(&self, starved: bool) -> bool {
        let mut state = self.lock();
        let changed = state.circulation_starved != starved;
        state.circulation_starved = starved;

        if changed && starved {
            tracing::warn!("the sump keeps running dry, circulation is starved");
        } else if changed {
            tracing::info!("the sump stayed wet, circulation recovered");
        }

        changed
    }

    pub fn report_level_sensors(&self, suspect: bool) -> bool {
        let mut state = self.lock();
        let changed = state.level_sensors_suspect != suspect;
        state.level_sensors_suspect = suspect;

        if changed && suspect {
            tracing::warn!("the level sensor harness looks unplugged or shorted, ignoring it");
        } else if changed {
            tracing::info!("the level sensor harness reads plausibly again");
        }

        changed
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("pump mutex poisoned")
    }
}

#[cfg(test)]
mod tests;
