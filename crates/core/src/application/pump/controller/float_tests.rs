use std::sync::Arc;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::*;
use crate::domain::floats::FloatRole;
use crate::domain::pump::{
    Blocker, OperationResult, OperationState, PumpId, WaterChangePlan, DOUBT_LIMIT_S,
};
use crate::domain::water::WaterLevelRole;
use crate::ports::inbound::{PumpControl, StartError};
use crate::ports::outbound::PumpStatusSource;

const LONG_DRAIN: WaterChangePlan = WaterChangePlan {
    drain_s: 60,
    settle_s: 5,
    refill_s: 60,
};

#[test]
fn a_tripped_sump_minimum_stops_the_return_and_holds_it_for_thirty_seconds() {
    let mut rig = Rig::new();
    let floats = rig.fit_floats();
    let levels = healthy();
    rig.run_floats(&floats, 2, Some(&levels), &[]);
    assert_eq!(rig.pins(), [true, true, false, false]);

    rig.run_floats(&floats, 1, Some(&levels), &[FloatRole::SumpMin]);
    assert_eq!(rig.pins(), [false, false, false, false]);
    assert_eq!(
        rig.service.status().channels.return_pump.blocked_by,
        Some(Blocker::FloatSumpMin)
    );

    rig.run_floats(&floats, 29, Some(&levels), &[]);
    assert!(!rig.pins()[PumpId::Return.index()]);
    rig.run_floats(&floats, 1, Some(&levels), &[]);
    assert!(rig.pins()[PumpId::Return.index()]);
}

#[test]
fn the_sump_minimum_acts_without_level_readings() {
    let mut rig = Rig::new();
    let floats = rig.fit_floats();
    rig.run_floats(&floats, 1, None, &[FloatRole::SumpMin]);
    assert!(!rig.pins()[PumpId::Return.index()]);
}

#[test]
fn unreadable_floats_refuse_a_water_change_but_not_a_top_off() {
    let mut rig = Rig::new();
    let _floats = rig.fit_floats();
    rig.run(2, Some(&healthy()));
    assert_eq!(
        rig.service.start_water_change(LONG_DRAIN),
        Err(StartError::Blocked(Blocker::FloatsUnavailable))
    );
    rig.service.start_top_off(60).expect("top-off");
}

#[test]
fn a_tripped_sump_maximum_ends_the_refill_with_an_overflow() {
    let mut rig = Rig::new();
    let floats = rig.fit_floats();
    let levels = healthy();
    rig.run_floats(&floats, 2, Some(&levels), &[]);
    rig.service.start_top_off(60).expect("top-off");
    rig.run_floats(&floats, 2, Some(&levels), &[]);
    assert!(rig.pins()[PumpId::Makeup.index()]);

    rig.run_floats(&floats, 1, Some(&levels), &[FloatRole::SumpMax]);
    assert!(!rig.pins()[PumpId::Makeup.index()]);
    assert_eq!(
        rig.service
            .status()
            .last_top_off
            .map(|record| record.result),
        Some(OperationResult::Overflow)
    );
}

#[test]
fn a_drain_under_a_tripped_sump_minimum_counts_no_time_and_aborts() {
    let mut rig = Rig::new();
    let floats = rig.fit_floats();
    let levels = healthy();
    rig.run_floats(&floats, 2, Some(&levels), &[]);
    rig.service.start_water_change(LONG_DRAIN).expect("idle");
    rig.run_floats(&floats, 4, Some(&levels), &[]);
    let drained = rig.service.status().operation.drain_ran_s;
    assert!(drained > 0);

    rig.run_floats(&floats, 10, Some(&levels), &[FloatRole::SumpMin]);
    assert!(!rig.pins()[PumpId::Drain.index()]);
    assert_eq!(rig.service.status().operation.drain_ran_s, drained);

    rig.run_floats(
        &floats,
        u64::from(DOUBT_LIMIT_S),
        Some(&levels),
        &[FloatRole::SumpMin],
    );
    let status = rig.service.status();
    assert_eq!(status.operation.state, OperationState::Idle);
    assert_eq!(
        status.last_water_change.map(|record| record.result),
        Some(OperationResult::Aborted)
    );
}

#[test]
fn a_float_contradicting_the_pump_sensor_marks_it_suspect() {
    let mut rig = Rig::new();
    let floats = rig.fit_floats();
    let levels = healthy();
    rig.run_floats(&floats, 32, Some(&levels), &[FloatRole::SumpMin]);
    assert_eq!(rig.service.float_suspects(), vec![WaterLevelRole::SumpPump]);
    rig.run_floats(&floats, 32, Some(&levels), &[]);
    assert!(rig.service.float_suspects().is_empty());
}

#[test]
fn a_drain_resumed_under_a_tripped_sump_minimum_ends_instead_of_waiting() {
    let store = Arc::new(VolatilePumpStore::default());
    seed_checkpoint(&store, interrupted_drain(EPOCH - 20), Some(EPOCH - 10));
    let mut rig = Rig::build(Arc::clone(&store), TestClock::synced(EPOCH), None);
    let floats = rig.fit_floats();
    let levels = healthy();

    rig.run_floats(&floats, 2, Some(&levels), &[FloatRole::SumpMin]);
    assert_eq!(
        rig.service.status().operation.state,
        OperationState::Draining
    );
    assert!(!rig.pins()[PumpId::Drain.index()]);

    rig.run_floats(
        &floats,
        u64::from(DOUBT_LIMIT_S),
        Some(&levels),
        &[FloatRole::SumpMin],
    );
    let status = rig.service.status();
    assert_eq!(status.operation.state, OperationState::Idle);
    assert_eq!(
        status.last_water_change.map(|record| record.result),
        Some(OperationResult::Aborted)
    );
}
