use super::checkpoint::Checkpoint;
use super::drained::Drained;
use super::history::History;
use super::hold::Hold;
use super::overrides::Overrides;
use super::runtime::Runtime;
use super::{load, read, Codec, PumpRecords};
use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::{interrupted_drain, seed_checkpoint, EPOCH, PLAN};
use crate::application::pump::service::{FinishedOperation, StoredOperation};
use crate::application::pump::state::{Activity, Expiry, FinishWrite, PendingFinish, State};
use crate::application::stored_record::RecordStatus;
use crate::domain::pump::{
    LastOperations, Operation, OperationKind, OperationPlan, OperationRecord, OperationResult,
    PumpSettings, RuntimeCounters,
};
use crate::domain::storage::{RecordFault, StorageFault};
use crate::ports::outbound::PumpRecord;

fn fresh_state() -> State {
    State::fresh(PumpSettings::DEFAULT, false)
}

#[test]
fn a_stored_hold_is_restored() {
    let store = VolatilePumpStore::default();
    store.put(PumpRecord::ReturnHold, b"true".to_vec());
    let mut state = fresh_state();

    load::<Hold, _>(&store, &mut PumpRecords::default(), &mut state);

    assert!(state.return_held_after_drain);
}

#[test]
fn stored_runtime_is_restored_in_milliseconds() {
    let store = VolatilePumpStore::default();
    store.put(
        PumpRecord::Runtime,
        br#"{"runtime_s":[5,0,0,0],"reset_at":[null,null,null,null]}"#.to_vec(),
    );
    let mut state = fresh_state();

    load::<Runtime, _>(&store, &mut PumpRecords::default(), &mut state);

    assert_eq!(state.runtime_ms[0], 5000);
}

#[test]
fn a_finished_marker_keeps_its_entries_and_takes_the_missing_ones_from_the_history() {
    let store = VolatilePumpStore::default();
    store.put(
        PumpRecord::LastOperations,
        br#"{"top_off":null,"water_change":null,"drained_at":500}"#.to_vec(),
    );
    let mut state = fresh_state();
    state.last.top_off = Some(record(OperationKind::TopOff, 900));
    state.pending_finish = Some(PendingFinish {
        kind: OperationKind::TopOff,
        next: FinishWrite::CopyHistory,
        reported: false,
    });

    load::<History, _>(&store, &mut PumpRecords::default(), &mut state);

    assert_eq!(state.last.top_off, Some(record(OperationKind::TopOff, 900)));
    assert_eq!(state.last.drained_at, Some(500));
}

#[test]
fn an_undecodable_override_record_leaves_no_override() {
    let store = VolatilePumpStore::default();
    store.put(PumpRecord::Overrides, b"not json".to_vec());
    let mut state = fresh_state();

    load::<Overrides, _>(&store, &mut PumpRecords::default(), &mut state);

    assert_eq!(state.overrides, [None, None]);
}

#[test]
fn an_active_checkpoint_resumes() {
    let store = VolatilePumpStore::default();
    seed_checkpoint(&store, interrupted_drain(EPOCH), Some(EPOCH));
    let mut state = fresh_state();

    load::<Checkpoint, _>(&store, &mut PumpRecords::default(), &mut state);

    assert!(matches!(state.activity, Activity::Resuming(_)));
}

fn record(kind: OperationKind, started_at: u64) -> OperationRecord {
    let plan = match kind {
        OperationKind::TopOff => OperationPlan::top_off(60),
        OperationKind::WaterChange => OperationPlan::water_change(PLAN),
        OperationKind::FullDrain => OperationPlan::full_drain(),
        OperationKind::FullFill => OperationPlan::full_fill(),
    };

    Operation::start(plan, Some(started_at)).record(OperationResult::Completed)
}

#[test]
fn every_record_starts_stored_and_reports_nothing() {
    let records = PumpRecords::default();

    assert_eq!(records.get(PumpRecord::Overrides), RecordStatus::Stored);
    assert!(records.faults().is_empty());
    assert_eq!(records.unread().count(), 0);
}

#[test]
fn unread_and_damaged_records_are_reported_with_their_keys() {
    let mut records = PumpRecords::default();
    records.set(PumpRecord::Overrides, RecordStatus::Unread);
    records.set(PumpRecord::LastOperations, RecordStatus::Damaged);

    assert_eq!(
        records.faults(),
        vec![
            StorageFault {
                record: "pump_ovr",
                fault: RecordFault::Unreadable,
            },
            StorageFault {
                record: "pump_last",
                fault: RecordFault::Damaged,
            },
        ]
    );
    assert_eq!(
        records.unread().collect::<Vec<_>>(),
        vec![PumpRecord::Overrides]
    );
}

#[test]
fn the_flood_record_is_never_reported() {
    let mut records = PumpRecords::default();
    records.set(PumpRecord::Flood, RecordStatus::Unread);

    assert!(records.faults().is_empty());
    assert_eq!(records.unread().count(), 0);
}

#[test]
fn an_absent_record_reads_as_stored_nothing() {
    let store = VolatilePumpStore::default();

    assert_eq!(read::<Hold, _>(&store), (None, RecordStatus::Stored));
}

#[test]
fn a_record_that_decodes_reads_as_a_stored_value() {
    let store = VolatilePumpStore::default();
    store.put(PumpRecord::ReturnHold, b"true".to_vec());

    assert_eq!(read::<Hold, _>(&store), (Some(true), RecordStatus::Stored));
}

#[test]
fn a_record_that_does_not_decode_is_damaged() {
    let store = VolatilePumpStore::default();
    store.put(PumpRecord::ReturnHold, b"not json".to_vec());

    assert_eq!(read::<Hold, _>(&store), (None, RecordStatus::Damaged));
}

#[test]
fn a_failing_read_is_unread() {
    let store = VolatilePumpStore::default();
    store.fail_reads(PumpRecord::ReturnHold, true);

    assert_eq!(read::<Hold, _>(&store), (None, RecordStatus::Unread));
}

#[test]
fn a_hold_that_cannot_be_loaded_holds_the_return_pump() {
    for status in [RecordStatus::Unread, RecordStatus::Damaged] {
        let mut state = fresh_state();

        Hold::restore(&mut state, None, status);

        assert!(state.return_held_after_drain, "{status:?}");
    }

    let mut state = fresh_state();
    Hold::restore(&mut state, None, RecordStatus::Stored);
    assert!(!state.return_held_after_drain);
}

#[test]
fn a_recovered_hold_never_lifts_the_one_in_ram_and_stores_it() {
    let mut state = fresh_state();
    state.return_held_after_drain = true;

    Hold::merge(&mut state, Some(false), None);

    assert!(state.return_held_after_drain);
    assert!(state.pending.hold);
}

#[test]
fn a_recovered_hold_is_taken_over() {
    let mut state = fresh_state();

    Hold::merge(&mut state, Some(true), None);

    assert!(state.return_held_after_drain);
}

#[test]
fn a_hold_released_while_unread_stays_released() {
    let mut state = fresh_state();
    state.pending.hold = true;

    Hold::merge(&mut state, Some(true), None);

    assert!(!state.return_held_after_drain);
    assert!(state.pending.hold);
}

#[test]
fn a_recovered_drained_flag_is_taken_over() {
    let mut state = fresh_state();

    Drained::merge(&mut state, Some(true), None);

    assert!(state.system_drained);
}

#[test]
fn a_drained_flag_never_lifts_the_boot_fallback_and_stores_it() {
    // The boot fallback (true, the record was unreadable) found missing on
    // recovery is kept and made durable rather than silently dropped.
    let mut state = fresh_state();
    state.system_drained = true;

    Drained::merge(&mut state, None, None);

    assert!(state.system_drained);
    assert!(state.pending.drained);
}

#[test]
fn a_drained_flag_cleared_while_unread_stays_cleared() {
    let mut state = fresh_state();
    state.pending.drained = true;

    Drained::merge(&mut state, Some(true), None);

    assert!(!state.system_drained);
    assert!(state.pending.drained);
}

#[test]
fn recovered_overrides_fill_only_untouched_slots_that_have_not_expired() {
    let stored = vec![
        serde_json::json!({ "expires_at": null }),
        serde_json::json!({ "expires_at": EPOCH - 1 }),
    ];
    let mut state = fresh_state();

    Overrides::merge(&mut state, Some(stored.clone()), Some(EPOCH));

    assert_eq!(state.overrides, [Some(Expiry::Never), None]);
    assert!(state.pending.overrides);

    let mut state = fresh_state();
    state.override_touched = [true, false];
    Overrides::merge(&mut state, Some(stored), None);
    assert_eq!(state.overrides, [None, Some(Expiry::Epoch(EPOCH - 1))]);
}

#[test]
fn recovered_runtime_adds_the_stored_seconds_except_on_a_reset_channel() {
    let mut state = fresh_state();
    state.runtime_ms = [2_000, 3_000, 0, 0];
    state.runtime_reset[1] = true;
    let stored = RuntimeCounters {
        runtime_s: [100, 200, 300, 0],
        reset_at: [Some(7), Some(8), None, None],
    };

    Runtime::merge(&mut state, Some(stored), None);

    assert_eq!(state.runtime_ms, [102_000, 3_000, 300_000, 0]);
    assert_eq!(state.reset_at, [Some(7), None, None, None]);
}

#[test]
fn a_recovered_active_checkpoint_is_suspended() {
    let mut state = fresh_state();
    let stored = StoredOperation::Active(crate::domain::pump::Checkpoint {
        operation: interrupted_drain(EPOCH),
        checkpoint_at: Some(EPOCH),
    });

    Checkpoint::merge(&mut state, Some(Some(stored)), None);

    assert!(matches!(state.activity, Activity::Suspended(_)));
}

#[test]
fn a_recovered_finished_marker_wins_over_the_stale_history() {
    let mut state = fresh_state();
    state.last.water_change = Some(record(OperationKind::WaterChange, 100));
    state.last.top_off = Some(record(OperationKind::TopOff, 50));
    let finished = LastOperations {
        water_change: Some(record(OperationKind::WaterChange, 900)),
        ..LastOperations::default()
    };
    let stored = StoredOperation::Finished(FinishedOperation {
        finished,
        kind: OperationKind::WaterChange,
    });

    Checkpoint::merge(&mut state, Some(Some(stored)), None);

    assert_eq!(state.last.water_change, finished.water_change);
    assert_eq!(state.last.top_off, Some(record(OperationKind::TopOff, 50)));
    assert!(state.pending_finish.is_some());
}

#[test]
fn recovered_history_fills_only_what_ram_lacks_and_keeps_the_latest_drain() {
    let mut state = fresh_state();
    state.last.top_off = Some(record(OperationKind::TopOff, 900));
    state.last.drained_at = Some(10);

    History::merge(
        &mut state,
        Some(serde_json::json!({
            "top_off": null,
            "water_change": null,
            "drained_at": 500
        })),
        None,
    );

    assert_eq!(state.last.top_off, Some(record(OperationKind::TopOff, 900)));
    assert_eq!(state.last.drained_at, Some(500));
}
