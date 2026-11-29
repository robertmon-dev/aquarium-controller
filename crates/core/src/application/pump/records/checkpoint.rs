use super::Codec;
use crate::application::pump::service::StoredOperation;
use crate::application::pump::state::{Activity, FinishWrite, PendingFinish, State};
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Checkpoint;

impl Codec for Checkpoint {
    const RECORD: PumpRecord = PumpRecord::Checkpoint;
    type Stored = Option<StoredOperation>;

    fn restore(state: &mut State, stored: Option<Self::Stored>) {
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
}
