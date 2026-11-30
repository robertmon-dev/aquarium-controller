use super::Codec;
use crate::application::pump::schedule::Schedule;
use crate::application::pump::state::State;
use crate::application::stored_record::RecordStatus;
use crate::domain::pump::PumpSettings;
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct Settings;

impl Codec for Settings {
    const RECORD: PumpRecord = PumpRecord::Settings;
    type Stored = PumpSettings;

    fn accept(stored: &PumpSettings) -> bool {
        match stored.validate() {
            Ok(()) => true,
            Err(reason) => {
                tracing::warn!(
                    record = Self::RECORD.key(),
                    reason,
                    "stored pump settings are invalid, using the defaults"
                );
                false
            }
        }
    }

    fn restore(state: &mut State, stored: Option<PumpSettings>, _status: RecordStatus) {
        if let Some(stored) = stored {
            state.schedule = Schedule::compile(&stored, None);
            state.settings = stored;
        }
    }

    fn merge(state: &mut State, stored: Option<PumpSettings>, _epoch: Option<u64>) {
        if let Some(stored) = stored {
            state.schedule = Schedule::compile(&stored, Some(&state.schedule));
            state.settings = stored;
        }
    }
}
