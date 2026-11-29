use super::{entry, Codec};
use crate::application::pump::state::{Expiry, State};
use crate::domain::pump::StoredOverride;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Overrides;

impl Codec for Overrides {
    const RECORD: PumpRecord = PumpRecord::Overrides;
    type Stored = Vec<serde_json::Value>;

    fn restore(state: &mut State, stored: Option<Self::Stored>) {
        if let Some(entries) = stored {
            state.overrides = decode(&entries);
        }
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
