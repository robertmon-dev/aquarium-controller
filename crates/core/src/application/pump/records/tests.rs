use super::checkpoint::Checkpoint;
use super::history::History;
use super::hold::Hold;
use super::overrides::Overrides;
use super::runtime::Runtime;
use super::{load, Codec};
use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::{interrupted_drain, seed_checkpoint, EPOCH};
use crate::application::pump::state::{Activity, FinishWrite, PendingFinish, State};
use crate::domain::pump::{OperationKind, PumpSettings};
use crate::ports::outbound::PumpRecord;

fn fresh_state() -> State {
    State::fresh(PumpSettings::DEFAULT, false)
}

#[test]
fn a_stored_hold_is_restored() {
    let store = VolatilePumpStore::default();
    store.put(PumpRecord::ReturnHold, b"true".to_vec());
    let mut state = fresh_state();

    load::<Hold, _>(&store, &mut state);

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

    load::<Runtime, _>(&store, &mut state);

    assert_eq!(state.runtime_ms[0], 5000);
}

#[test]
fn history_is_skipped_when_the_checkpoint_carries_a_finished_operation() {
    let mut state = fresh_state();
    state.pending_finish = Some(PendingFinish {
        kind: OperationKind::TopOff,
        next: FinishWrite::CopyHistory,
        reported: false,
    });

    assert!(!History::wanted(&state));
}

#[test]
fn an_undecodable_override_record_leaves_no_override() {
    let store = VolatilePumpStore::default();
    store.put(PumpRecord::Overrides, b"not json".to_vec());
    let mut state = fresh_state();

    load::<Overrides, _>(&store, &mut state);

    assert_eq!(state.overrides, [None, None]);
}

#[test]
fn an_active_checkpoint_resumes() {
    let store = VolatilePumpStore::default();
    seed_checkpoint(&store, interrupted_drain(EPOCH), Some(EPOCH));
    let mut state = fresh_state();

    load::<Checkpoint, _>(&store, &mut state);

    assert!(matches!(state.activity, Activity::Resuming(_)));
}
