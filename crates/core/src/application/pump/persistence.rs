use serde::Serialize;

use super::service::{FinishedOperation, PumpService};
use super::state::{Activity, FinishWrite, State};
use crate::application::stored_record::RecordStatus;
use crate::domain::pump::{Checkpoint, Operation, OperationKind};
use crate::ports::outbound::{Clock, PumpRecord, PumpStore};

pub(super) const UNREAD: &str = "the stored pump record could not be read back";

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub fn checkpoint(&self) -> bool {
        self.persist_progress(true)
    }

    pub fn persist_pending(&self) {
        self.persist_progress(false);
    }

    pub(super) fn persist_progress(&self, checkpoint_due: bool) -> bool {
        let mut state = self.lock();
        state.pending.checkpoint |= checkpoint_due;
        self.flush_pending(&mut state);
        !state.checkpoint_failed
    }

    pub(super) fn flush_pending(&self, state: &mut State) {
        self.recover_on_pass(state);
        let pending = std::mem::take(&mut state.pending);

        if let Err(reason) = self.flush_finish(state) {
            if let Some(finish) = state
                .pending_finish
                .as_mut()
                .filter(|finish| !finish.reported)
            {
                tracing::error!(reason, "pump completion is pending in storage, retrying");
                finish.reported = true;
            }
        }
        if pending.last {
            if let Err(reason) = self.write(PumpRecord::LastOperations, &state.last) {
                if reason != UNREAD {
                    tracing::warn!(reason, "pump history will be retried");
                }
                state.pending.last = true;
            }
        }

        if pending.checkpoint {
            if let Activity::Running(operation) = &state.activity {
                let written = self.write(
                    PumpRecord::Checkpoint,
                    &Checkpoint {
                        operation: operation.clone(),
                        checkpoint_at: self.clock.epoch_seconds(),
                    },
                );
                if let Err(reason) = written {
                    tracing::error!(
                        reason,
                        "pump checkpoint not stored, water transfer waits for it"
                    );
                }
                state.checkpoint_failed = written.is_err();
            }
        }

        if pending.overrides || pending.override_retry {
            match self.write(PumpRecord::Overrides, &state.stored_overrides()) {
                Ok(()) => state.override_write_reported = false,
                Err(reason) => {
                    if reason != UNREAD && !state.override_write_reported {
                        tracing::warn!(reason, "pump overrides will be retried");
                        state.override_write_reported = true;
                    }
                    state.pending.override_retry = true;
                }
            }
        }

        if pending.hold {
            if let Err(reason) = self.write(PumpRecord::ReturnHold, &state.return_held_after_drain)
            {
                if reason != UNREAD {
                    tracing::warn!(reason, "return pump hold will be retried");
                }
                state.pending.hold = true;
            }
        }

        if pending.drained {
            let flushed = if state.system_drained {
                self.write(PumpRecord::Drained, &true)
            } else {
                self.erase(PumpRecord::Drained)
            };
            if let Err(reason) = flushed {
                if reason != UNREAD {
                    tracing::warn!(reason, "the drained flag will be retried");
                }
                state.pending.drained = true;
            }
        }

        if let Some(events) = &self.events {
            for event in pending.events {
                let _ = events.send(event);
            }
        }
    }

    fn flush_finish(&self, state: &mut State) -> Result<(), &'static str> {
        let Some(finish) = &mut state.pending_finish else {
            return Ok(());
        };
        if finish.next == FinishWrite::MarkFinished {
            let marker = FinishedOperation {
                finished: state.last,
                kind: finish.kind,
            };
            if self.write(PumpRecord::Checkpoint, &marker).is_ok() {
                finish.next = FinishWrite::CopyHistory;
            } else {
                self.write(PumpRecord::LastOperations, &state.last)?;
                finish.next = FinishWrite::InvalidateActive;
            }
        }

        if finish.next == FinishWrite::InvalidateActive {
            self.invalidate_checkpoint()?;
        } else {
            self.write(PumpRecord::LastOperations, &state.last)?;
            if let Err(reason) = self.erase(PumpRecord::Checkpoint) {
                tracing::warn!(reason, "archived pump completion remains in storage");
            }
        }
        state.pending_finish = None;
        Ok(())
    }

    fn invalidate_checkpoint(&self) -> Result<(), &'static str> {
        let Err(reason) = self.erase(PumpRecord::Checkpoint) else {
            return Ok(());
        };

        tracing::debug!(reason, "pump checkpoint not erased, writing a tombstone");
        self.write(PumpRecord::Checkpoint, &None::<Checkpoint>)
    }

    pub(super) fn record_ahead(
        &self,
        state: &mut State,
        operation: &Operation,
        epoch: Option<u64>,
    ) -> Result<(), &'static str> {
        if let Some(finish) = state
            .pending_finish
            .filter(|finish| finish.next != FinishWrite::InvalidateActive)
        {
            match self.write(PumpRecord::LastOperations, &state.last) {
                Ok(()) => {}
                Err(UNREAD) if finish.kind == OperationKind::TopOff => state.pending.last = true,
                Err(reason) => return Err(reason),
            }
        }
        self.write(
            PumpRecord::Checkpoint,
            &Checkpoint {
                operation: operation.clone(),
                checkpoint_at: epoch,
            },
        )?;
        state.pending_finish = None;
        state.checkpoint_failed = false;
        Ok(())
    }

    pub fn flush_runtime(&self) {
        let state = self.lock();
        self.persist(PumpRecord::Runtime, &state.runtime());
    }

    pub(super) fn write<T: Serialize>(
        &self,
        record: PumpRecord,
        value: &T,
    ) -> Result<(), &'static str> {
        self.writable(record)?;
        let bytes =
            serde_json::to_vec(value).map_err(|_| "the pump record could not be encoded")?;
        self.store.store(record, &bytes)?;
        self.records().set(record, RecordStatus::Stored);
        Ok(())
    }

    pub(super) fn erase(&self, record: PumpRecord) -> Result<(), &'static str> {
        self.writable(record)?;
        self.store.erase(record)?;
        self.records().set(record, RecordStatus::Stored);
        Ok(())
    }

    fn writable(&self, record: PumpRecord) -> Result<(), &'static str> {
        if self.records().get(record) == RecordStatus::Unread {
            return Err(UNREAD);
        }
        Ok(())
    }

    pub(super) fn persist<T: Serialize>(&self, record: PumpRecord, value: &T) {
        match self.write(record, value) {
            Ok(()) => {}
            Err(UNREAD) => tracing::debug!(
                record = record.key(),
                "pump record write waits for a readable record"
            ),
            Err(reason) => {
                tracing::error!(record = record.key(), reason, "pump record not stored");
            }
        }
    }
}

#[cfg(test)]
mod failure_tests;
#[cfg(test)]
mod tests;
