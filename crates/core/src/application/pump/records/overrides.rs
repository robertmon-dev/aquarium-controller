use super::{entry, Codec};
use crate::application::pump::state::{Expiry, State};
use crate::application::stored_record::RecordStatus;
use crate::domain::pump::StoredOverride;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Overrides;

impl Codec for Overrides {
    const RECORD: PumpRecord = PumpRecord::Overrides;
    type Stored = Vec<serde_json::Value>;

    fn restore(state: &mut State, stored: Option<Self::Stored>, _status: RecordStatus) {
        if let Some(entries) = stored {
            state.overrides = decode(&entries);
        }
    }

    fn merge(state: &mut State, stored: Option<Self::Stored>, epoch: Option<u64>) {
        let recovered = stored.map_or([None; 2], |entries| decode(&entries));
        for ((slot, stored), touched) in state
            .overrides
            .iter_mut()
            .zip(recovered)
            .zip(state.override_touched)
        {
            let expired =
                matches!((stored, epoch), (Some(Expiry::Epoch(at)), Some(now)) if now >= at);
            if !touched && !expired {
                *slot = stored;
            }
        }
        state.pending.overrides = true;
    }
}

fn decode(entries: &[serde_json::Value]) -> [Option<Expiry>; 2] {
    let mut slots = [None; 2];

    for (slot, value) in slots.iter_mut().zip(entries) {
        *slot = entry::<StoredOverride>(PumpRecord::Overrides, value)
            .map(|stored| stored.expires_at.map_or(Expiry::Never, Expiry::Epoch));
    }

    slots
}
