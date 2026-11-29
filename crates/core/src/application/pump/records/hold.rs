use super::Codec;
use crate::application::pump::state::State;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Hold;

impl Codec for Hold {
    const RECORD: PumpRecord = PumpRecord::ReturnHold;
    type Stored = bool;

    fn restore(state: &mut State, stored: Option<bool>) {
        state.return_held_after_drain = stored.unwrap_or(false);
    }
}
