use super::Codec;
use crate::application::pump::state::State;
use crate::application::stored_record::RecordStatus;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Hold;

impl Codec for Hold {
    const RECORD: PumpRecord = PumpRecord::ReturnHold;
    type Stored = bool;

    fn restore(state: &mut State, stored: Option<bool>, status: RecordStatus) {
        state.return_held_after_drain = match status {
            RecordStatus::Stored => stored.unwrap_or(false),
            RecordStatus::Unread | RecordStatus::Damaged => {
                tracing::error!("return pump hold not loaded, holding the return pump off");
                true
            }
        };
    }

    fn merge(state: &mut State, stored: Option<bool>, _epoch: Option<u64>) {
        if state.pending.hold && !state.return_held_after_drain {
            return;
        }
        let stored = stored.unwrap_or(false);
        state.return_held_after_drain |= stored;
        state.pending.hold |= state.return_held_after_drain != stored;
    }
}
