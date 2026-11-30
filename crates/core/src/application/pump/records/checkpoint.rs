use super::history::merged;
use super::Codec;
use crate::application::pump::service::StoredOperation;
use crate::application::pump::state::{Activity, FinishWrite, PendingFinish, State};
use crate::application::stored_record::RecordStatus;
use crate::ports::outbound::{PumpRecord, PumpStore};

pub(in crate::application::pump) struct Checkpoint;

impl Codec for Checkpoint {
    const RECORD: PumpRecord = PumpRecord::Checkpoint;
    type Stored = Option<StoredOperation>;

    fn prepare_recovery(
        store: &impl PumpStore,
        stored: &Option<Self::Stored>,
    ) -> Result<(), &'static str> {
        if let Some(Some(StoredOperation::Active(checkpoint))) = stored {
            let marker = StoredOperation::Suspended {
                suspended: checkpoint.operation.clone(),
            };
            let bytes = serde_json::to_vec(&marker)
                .map_err(|_| "the suspended operation could not be encoded")?;
            store.store(Self::RECORD, &bytes)?;
        }
        Ok(())
    }

    fn restore(state: &mut State, stored: Option<Self::Stored>, _status: RecordStatus) {
        match stored.flatten() {
            Some(StoredOperation::Finished(record)) => {
                state.last = record.finished;
                state.pending_finish = Some(PendingFinish {
                    kind: record.kind,
                    next: FinishWrite::CopyHistory,
                    reported: false,
                });
            }
            Some(StoredOperation::Active(checkpoint)) => {
                state.activity = Activity::Resuming(checkpoint);
            }
            Some(StoredOperation::Suspended { suspended }) => {
                state.activity = Activity::Suspended(suspended)
            }
            None => {}
        }
    }

    fn merge(state: &mut State, stored: Option<Self::Stored>, _epoch: Option<u64>) {
        match stored.flatten() {
            Some(StoredOperation::Active(checkpoint))
                if matches!(state.activity, Activity::Idle) =>
            {
                tracing::warn!("an interrupted pump operation was read back, suspending it");
                state.activity = Activity::Suspended(checkpoint.operation);
            }
            Some(StoredOperation::Suspended { suspended })
                if matches!(state.activity, Activity::Idle) =>
            {
                state.activity = Activity::Suspended(suspended);
            }
            Some(StoredOperation::Finished(record)) if state.pending_finish.is_none() => {
                state.last = merged(record.finished, state.last);
                state.pending_finish = Some(PendingFinish {
                    kind: record.kind,
                    next: FinishWrite::CopyHistory,
                    reported: false,
                });
            }
            _ => {}
        }
    }
}
