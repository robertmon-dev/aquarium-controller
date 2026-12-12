use core::time::Duration;

use super::*;
use crate::domain::pump::{Blocker, OperationKind, Phase};
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot, WaterLevelState};

const SECOND: Duration = Duration::from_secs(1);

fn tripped(roles: &[FloatRole]) -> FloatConditions {
    FloatConditions::from_input(FloatInput::Reading(FloatSnapshot::with(roles)))
}

#[test]
fn the_input_maps_onto_conditions() {
    assert_eq!(
        FloatConditions::from_input(FloatInput::NotFitted),
        FloatConditions::default()
    );
    let unavailable = FloatConditions::from_input(FloatInput::Unavailable);
    assert!(unavailable.unavailable && !unavailable.sump_min);

    let reading = tripped(&[FloatRole::SumpMin, FloatRole::ReservoirMax]);
    assert!(reading.sump_min && reading.reservoir_max);
    assert!(!reading.sump_max && !reading.reservoir_min && !reading.unavailable);
}

#[test]
fn all_four_tripped_at_once_points_at_the_float_supply() {
    assert!(FloatSnapshot::with(&FloatRole::ALL).power_suspect());
    assert!(!FloatSnapshot::with(&[FloatRole::SumpMin]).power_suspect());
}

#[test]
fn a_top_off_may_start_over_a_tripped_sump_minimum() {
    let floats = tripped(&[FloatRole::SumpMin]);
    assert_eq!(floats.start_blocker(OperationKind::TopOff), None);
    assert_eq!(
        floats.start_blocker(OperationKind::WaterChange),
        Some(Blocker::FloatSumpMin)
    );
}

#[test]
fn only_a_water_change_waits_for_readable_floats() {
    let floats = FloatConditions::from_input(FloatInput::Unavailable);
    assert_eq!(floats.start_blocker(OperationKind::TopOff), None);
    assert_eq!(
        floats.start_blocker(OperationKind::WaterChange),
        Some(Blocker::FloatsUnavailable)
    );
}

#[test]
fn the_maximum_and_reservoir_floats_refuse_both_operations() {
    for (role, blocker) in [
        (FloatRole::SumpMax, Blocker::FloatSumpMax),
        (FloatRole::ReservoirMin, Blocker::FloatReservoirMin),
    ] {
        for kind in [OperationKind::TopOff, OperationKind::WaterChange] {
            assert_eq!(tripped(&[role]).start_blocker(kind), Some(blocker));
        }
    }
}

#[test]
fn a_full_fill_starts_over_a_low_sump_and_an_empty_barrel_but_needs_readable_floats() {
    let kind = OperationKind::FullFill;
    assert_eq!(tripped(&[FloatRole::SumpMin]).start_blocker(kind), None);
    assert_eq!(
        tripped(&[FloatRole::ReservoirMin]).start_blocker(kind),
        None
    );
    assert_eq!(
        tripped(&[FloatRole::SumpMax]).start_blocker(kind),
        Some(Blocker::FloatSumpMax)
    );
    let unavailable = FloatConditions::from_input(FloatInput::Unavailable);
    assert_eq!(
        unavailable.start_blocker(kind),
        Some(Blocker::FloatsUnavailable)
    );
    assert_eq!(
        unavailable.resume_blocker(kind, Phase::BatchPumping),
        Some(Blocker::FloatsUnavailable)
    );
}

#[test]
fn resuming_checks_what_the_phase_needs() {
    let low = tripped(&[FloatRole::SumpMin]);
    let kind = OperationKind::WaterChange;
    assert_eq!(low.resume_blocker(kind, Phase::Draining), None);
    assert_eq!(low.resume_blocker(kind, Phase::Refilling), None);

    let empty = tripped(&[FloatRole::ReservoirMin]);
    assert_eq!(empty.resume_blocker(kind, Phase::Draining), None);
    assert_eq!(
        empty.resume_blocker(kind, Phase::Refilling),
        Some(Blocker::FloatReservoirMin)
    );
}

#[test]
fn the_sump_minimum_stays_tripped_for_thirty_seconds_after_it_clears() {
    let mut hold = SumpMinHold::default();
    assert!(hold.apply(tripped(&[FloatRole::SumpMin]), SECOND).sump_min);
    for _ in 0..29 {
        assert!(hold.apply(tripped(&[]), SECOND).sump_min);
    }
    assert!(!hold.apply(tripped(&[]), SECOND).sump_min);
}

#[test]
fn unreadable_floats_drop_the_hold() {
    let mut hold = SumpMinHold::default();
    hold.apply(tripped(&[FloatRole::SumpMin]), SECOND);
    let unavailable = FloatConditions::from_input(FloatInput::Unavailable);
    assert!(!hold.apply(unavailable, SECOND).sump_min);
    assert!(!hold.apply(tripped(&[]), SECOND).sump_min);
}

fn wet(roles: &[WaterLevelRole]) -> WaterLevelSnapshot {
    let mut snapshot = WaterLevelSnapshot::dry();
    for reading in &mut snapshot.sensors {
        if roles.contains(&reading.role) {
            reading.state = WaterLevelState::Wet;
        }
    }
    snapshot
}

#[test]
fn a_lasting_contradiction_makes_the_sensor_suspect_and_agreement_clears_it() {
    let mut watch = FloatWatch::default();
    let levels = wet(&[WaterLevelRole::SumpPump, WaterLevelRole::SumpReserve]);
    let stop = Some(WaterLevelRole::SumpReturnLevel);
    for _ in 0..29 {
        let suspects = watch.update(tripped(&[FloatRole::SumpMin]), Some(&levels), stop, SECOND);
        assert!(suspects.is_empty());
    }
    assert_eq!(
        watch.update(tripped(&[FloatRole::SumpMin]), Some(&levels), stop, SECOND),
        vec![WaterLevelRole::SumpPump]
    );
    assert_eq!(
        watch.update(tripped(&[]), None, stop, SECOND),
        vec![WaterLevelRole::SumpPump]
    );
    for _ in 0..30 {
        watch.update(tripped(&[]), Some(&levels), stop, SECOND);
    }
    assert!(watch
        .update(tripped(&[]), Some(&levels), stop, SECOND)
        .is_empty());
}

#[test]
fn a_maximum_float_over_a_dry_stop_sensor_makes_it_suspect() {
    let mut watch = FloatWatch::default();
    let levels = wet(&[]);
    let stop = Some(WaterLevelRole::SumpMechanical);
    let mut suspects = Vec::new();
    for _ in 0..30 {
        suspects = watch.update(tripped(&[FloatRole::SumpMax]), Some(&levels), stop, SECOND);
    }
    assert_eq!(suspects, vec![WaterLevelRole::SumpMechanical]);
}

#[test]
fn the_telemetry_block_reports_each_float() {
    let dto = FloatsMetricsDto::new(
        Some(FloatSnapshot::with(&[FloatRole::SumpMax])),
        vec![WaterLevelRole::SumpReturnLevel],
        None,
    );
    assert!(dto.available && !dto.power_suspect);
    assert_eq!(dto.sump_max, Some(FloatState::Tripped));
    assert_eq!(dto.sump_min, Some(FloatState::Ok));

    let missing = FloatsMetricsDto::new(None, Vec::new(), None);
    assert!(!missing.available);
    assert_eq!(missing.sump_min, None);
}
