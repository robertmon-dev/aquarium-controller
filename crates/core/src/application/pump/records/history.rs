use super::{entry, Codec};
use crate::application::pump::state::State;
use crate::application::stored_record::RecordStatus;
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

    fn restore(state: &mut State, stored: Option<serde_json::Value>, _status: RecordStatus) {
        if let Some(stored) = stored.as_ref().and_then(decode) {
            state.last = if state.pending_finish.is_some() {
                merged(state.last, stored)
            } else {
                stored
            };
        }
    }

    fn merge(state: &mut State, stored: Option<serde_json::Value>, _epoch: Option<u64>) {
        if let Some(stored) = stored.as_ref().and_then(decode) {
            state.last = merged(state.last, stored);
        }
    }
}

pub(super) fn merged(first: LastOperations, second: LastOperations) -> LastOperations {
    LastOperations {
        top_off: first.top_off.or(second.top_off),
        water_change: first.water_change.or(second.water_change),
        full_drain: first.full_drain.or(second.full_drain),
        full_fill: first.full_fill.or(second.full_fill),
        drained_at: first.drained_at.max(second.drained_at),
        refill_pending: first.refill_pending.or(second.refill_pending),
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
        full_drain: entry(record, field("full_drain")),
        full_fill: entry(record, field("full_fill")),
        drained_at,
        refill_pending: entry(record, field("refill_pending")),
    })
}
