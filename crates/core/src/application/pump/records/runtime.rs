use super::Codec;
use crate::application::pump::state::State;
use crate::application::stored_record::RecordStatus;
use crate::domain::pump::RuntimeCounters;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Runtime;

impl Codec for Runtime {
    const RECORD: PumpRecord = PumpRecord::Runtime;
    type Stored = RuntimeCounters;

    fn restore(state: &mut State, stored: Option<RuntimeCounters>, _status: RecordStatus) {
        let stored = stored.unwrap_or_default();
        state.runtime_ms = stored.runtime_s.map(|seconds| seconds * 1000);
        state.reset_at = stored.reset_at;
    }

    fn merge(state: &mut State, stored: Option<RuntimeCounters>, _epoch: Option<u64>) {
        let stored = stored.unwrap_or_default();
        for (channel, reset) in state.runtime_reset.into_iter().enumerate() {
            if !reset {
                state.runtime_ms[channel] += stored.runtime_s[channel] * 1000;
                state.reset_at[channel] = stored.reset_at[channel];
            }
        }
    }
}
