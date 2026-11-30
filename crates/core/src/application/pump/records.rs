pub(super) mod checkpoint;
pub(super) mod history;
pub(super) mod hold;
pub(super) mod overrides;
pub(super) mod runtime;
pub(super) mod settings;

use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::state::State;
use crate::ports::outbound::{PumpRecord, PumpStore};

pub(super) trait Codec {
    const RECORD: PumpRecord;
    type Stored: DeserializeOwned;

    fn accept(_stored: &Self::Stored) -> bool {
        true
    }

    fn wanted(_state: &State) -> bool {
        true
    }

    fn restore(state: &mut State, stored: Option<Self::Stored>);
}

pub(super) fn read<C: Codec, S: PumpStore>(store: &S) -> Option<C::Stored> {
    let bytes = match store.load(C::RECORD) {
        Ok(bytes) => bytes?,
        Err(error) => {
            tracing::warn!(
                record = C::RECORD.key(),
                reason = error.reason(),
                "pump record could not be read"
            );
            return None;
        }
    };

    match serde_json::from_slice::<C::Stored>(&bytes) {
        Ok(stored) => C::accept(&stored).then_some(stored),
        Err(_) => {
            tracing::warn!(record = C::RECORD.key(), "stored pump record is unreadable");
            None
        }
    }
}

pub(super) fn load<C: Codec, S: PumpStore>(store: &S, state: &mut State) {
    if C::wanted(state) {
        C::restore(state, read::<C, S>(store));
    }
}

fn entry<T: DeserializeOwned>(record: PumpRecord, value: &serde_json::Value) -> Option<T> {
    match Option::<T>::deserialize(value) {
        Ok(entry) => entry,
        Err(_) => {
            tracing::warn!(
                record = record.key(),
                "stored pump entry is unreadable, dropping it"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests;
