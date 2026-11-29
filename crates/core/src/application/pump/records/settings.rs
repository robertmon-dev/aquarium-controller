use super::Codec;
use crate::application::pump::schedule::Schedule;
use crate::application::pump::state::State;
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

    fn restore(state: &mut State, stored: Option<PumpSettings>) {
        if let Some(stored) = stored {
            state.schedule = Schedule::compile(&stored, None);
            state.settings = stored;
        }
    }
}
