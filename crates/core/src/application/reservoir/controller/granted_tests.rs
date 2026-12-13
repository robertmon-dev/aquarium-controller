use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::application::reservoir::fixtures::*;
use crate::domain::reservoir::{BarrelBatch, FillResult, FillTrigger, ReservoirChannel};
use crate::domain::water::WaterLevelRole;
use crate::ports::outbound::BarrelOffConfirmation;

use ReservoirChannel::RoValve;

fn step(rig: &mut Rig, seconds: u64, times: u64) {
    for _ in 0..times {
        rig.now += Duration::from_secs(seconds);
        rig.clock.advance(seconds);
        rig.tick();
    }
}

fn last_result(rig: &Rig) -> Option<FillResult> {
    rig.status().last.map(|record| record.result)
}

#[test]
fn a_granted_hold_fills_the_barrel_and_reports_ready() {
    let mut rig = Rig::new(RO_ONLY);
    rig.levels = barrel(&[WaterLevelRole::SumpReserve]);
    rig.run(5);
    assert!(rig.status().fill.is_none());
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);

    rig.hold = BarrelHold::Granted;
    rig.run(3);
    assert_eq!(
        rig.status().fill.map(|fill| fill.trigger),
        Some(FillTrigger::Auto)
    );
    assert!(rig.relays.pin(RoValve));
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);

    rig.levels = barrel(&FULL);
    rig.run(2);
    assert_eq!(last_result(&rig), Some(FillResult::Completed));
    assert!(!rig.relays.pin(RoValve));
    assert_eq!(rig.service.batch(), BarrelBatch::Ready);

    rig.run(30);
    assert!(rig.status().fill.is_none());
    assert_eq!(rig.service.batch(), BarrelBatch::Ready);
}

#[test]
fn a_new_grant_never_reports_the_previous_batch_ready() {
    let mut rig = Rig::new(RO_ONLY);
    rig.hold = BarrelHold::Granted;
    rig.levels = barrel(&FULL);
    rig.run(3);
    assert_eq!(rig.service.batch(), BarrelBatch::Ready);

    rig.hold = BarrelHold::WaterOperation;
    rig.run(1);
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);

    rig.levels = barrel(&[]);
    rig.run(1);
    rig.hold = BarrelHold::Granted;
    rig.run(2);
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);
    assert!(rig.status().fill.is_some());
    assert!(rig.relays.pin(RoValve));
}

#[test]
fn a_granted_fill_reports_ready_only_on_target_tds() {
    let mut rig = Rig::new(TARGETED);
    rig.tds = Some(150.0);
    rig.levels = barrel(&FULL);
    rig.hold = BarrelHold::Granted;
    rig.run(30);
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);
    rig.run(60);
    assert_eq!(last_result(&rig), Some(FillResult::Completed));
    assert_eq!(rig.service.batch(), BarrelBatch::Ready);
}

#[test]
fn an_off_target_granted_fill_reports_failed() {
    let mut rig = Rig::new(TARGETED);
    rig.tds = Some(400.0);
    rig.levels = barrel(&FULL);
    rig.hold = BarrelHold::Granted;
    rig.run(90);
    assert_eq!(last_result(&rig), Some(FillResult::OffTarget));
    assert_eq!(rig.service.batch(), BarrelBatch::Failed);

    rig.run(120);
    assert!(rig.status().fill.is_none());
    assert_eq!(rig.service.batch(), BarrelBatch::Failed);
}

#[test]
fn a_latched_barrel_fault_reports_failed() {
    let mut rig = Rig::new(RO_ONLY);
    rig.leak = Some(true);
    rig.run(1);
    assert!(rig.status().fault.is_some());
    rig.leak = Some(false);

    rig.hold = BarrelHold::Granted;
    rig.run(3);
    assert!(rig.status().fill.is_none());
    assert_eq!(rig.service.batch(), BarrelBatch::Failed);
}

#[test]
fn inlet_duty_rest_counts_as_waiting_not_failure() {
    let mut rig = Rig::new(RO_ONLY);
    rig.levels = barrel(&HALF);
    rig.hold = BarrelHold::Granted;
    rig.run(3);
    assert!(rig.relays.pin(RoValve));

    step(&mut rig, 60, 91);
    assert!(rig.status().rest_remaining_s.ro.is_some());
    assert!(!rig.relays.pin(RoValve));
    assert!(rig.status().fill.is_some());
    assert!(rig.status().fault.is_none());
    assert_eq!(last_result(&rig), None);
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);

    step(&mut rig, 60, 16);
    rig.run(3);
    assert!(rig.relays.pin(RoValve));
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);

    rig.levels = barrel(&FULL);
    rig.run(2);
    assert_eq!(last_result(&rig), Some(FillResult::Completed));
    assert_eq!(rig.service.batch(), BarrelBatch::Ready);
}

#[test]
fn a_fill_paused_by_the_operation_becomes_the_batch_fill() {
    let mut rig = Rig::new(RO_ONLY);
    rig.start_fill().expect("started");
    rig.run(3);
    rig.hold = BarrelHold::WaterOperation;
    rig.run(2);
    assert!(!rig.relays.pin(RoValve));
    let markers = rig.store.marker_writes.load(Ordering::Relaxed);

    rig.hold = BarrelHold::Granted;
    rig.run(3);
    assert!(rig.relays.pin(RoValve));
    rig.levels = barrel(&FULL);
    rig.run(5);

    assert_eq!(last_result(&rig), Some(FillResult::Completed));
    assert_eq!(rig.service.batch(), BarrelBatch::Ready);
    assert_eq!(rig.store.marker_writes.load(Ordering::Relaxed), markers);
}

#[test]
fn a_fill_released_over_an_emptied_barrel_primes_again() {
    let mut rig = Rig::new(RO_ONLY);
    rig.levels = barrel(&HALF);
    rig.start_fill().expect("started");
    rig.run(3);
    rig.hold = BarrelHold::WaterOperation;
    rig.run(3);

    rig.levels = barrel(&[]);
    rig.run(3);
    rig.hold = BarrelHold::Granted;
    rig.run(30);

    assert!(rig.status().fill.is_some());
    assert!(rig.relays.pin(RoValve));
    assert_eq!(rig.service.batch(), BarrelBatch::Waiting);
}
