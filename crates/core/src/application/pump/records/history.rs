use super::{entry, Codec};
use crate::application::pump::state::State;
use crate::domain::pump::{LastOperations, OperationRecord};
use crate::ports::outbound::PumpRecord;

pub(in crate::application::pump) struct History;

impl Codec for History {
    const RECORD: PumpRecord = PumpRecord::LastOperations;
    type Stored = serde_json::Value;

    fn accept(stored: &serde_json::Value) -> bool {
        let object = stored.is_object();
        if !object {
            tracing::warn!(
                record = Self::RECORD.key(),
                "stored pump record is unreadable"
            );
        }
        object
    }

    fn wanted(state: &State) -> bool {
        state.pending_finish.is_none()
    }

    fn restore(state: &mut State, stored: Option<serde_json::Value>) {
        if let Some(last) = stored.as_ref().and_then(decode) {
            state.last = last;
        }
    }
}

fn decode(value: &serde_json::Value) -> Option<LastOperations> {
    let record = PumpRecord::LastOperations;
    let fields = value.as_object()?;
    let field = |name: &str| fields.get(name).unwrap_or(&serde_json::Value::Null);

    let water_change: Option<OperationRecord> = entry(record, field("water_change"));
    let drained_at = if fields.contains_key("drained_at") {
        entry(record, field("drained_at"))
    } else {
        water_change
            .filter(|record| record.drain_ran_s > 0)
            .and_then(|record| record.started_at)
    };

    Some(LastOperations {
        top_off: entry(record, field("top_off")),
        water_change,
        drained_at,
    })
}
