use super::Codec;
use crate::application::pump::state::State;
use crate::application::stored_record::RecordStatus;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Drained;

impl Codec for Drained {
    const RECORD: PumpRecord = PumpRecord::Drained;
    type Stored = bool;

    fn restore(state: &mut State, stored: Option<bool>, status: RecordStatus) {
        let drained = match status {
            RecordStatus::Stored => stored.unwrap_or(false),
            RecordStatus::Unread | RecordStatus::Damaged => {
                tracing::error!("drained flag not loaded, treating the system as drained");
                true
            }
        };
        state.set_system_drained(drained);
    }

    fn merge(state: &mut State, stored: Option<bool>, _epoch: Option<u64>) {
        if state.pending.drained && !state.system_drained {
            return;
        }
        let stored = stored.unwrap_or(false);
        state.set_system_drained(state.system_drained | stored);
        state.pending.drained |= state.system_drained != stored;
    }
}
