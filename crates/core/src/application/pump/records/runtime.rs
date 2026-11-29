use super::Codec;
use crate::application::pump::state::State;
use crate::domain::pump::RuntimeCounters;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Runtime;

impl Codec for Runtime {
    const RECORD: PumpRecord = PumpRecord::Runtime;
    type Stored = RuntimeCounters;

    fn restore(state: &mut State, stored: Option<RuntimeCounters>) {
        let stored = stored.unwrap_or_default();
        state.runtime_ms = stored.runtime_s.map(|seconds| seconds * 1000);
        state.reset_at = stored.reset_at;
    }
}
