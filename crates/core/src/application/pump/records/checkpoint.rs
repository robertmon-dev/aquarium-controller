use super::history::merged;
use super::Codec;
use crate::application::pump::service::StoredOperation;
use crate::application::pump::state::{Activity, FinishWrite, PendingFinish, State};
use crate::application::stored_record::RecordStatus;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Checkpoint;

impl Codec for Checkpoint {
    const RECORD: PumpRecord = PumpRecord::Checkpoint;
    type Stored = Option<StoredOperation>;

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
