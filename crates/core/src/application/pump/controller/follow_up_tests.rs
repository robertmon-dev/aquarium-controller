use std::sync::Arc;

use crate::application::pump::fixtures::*;
use crate::domain::flood::FloodProbes;
use crate::domain::pump::{OperationKind, OperationResult, OperationState, PumpId, DOUBT_LIMIT_S};
use crate::domain::water::WaterLevelRole;
use crate::ports::inbound::PumpControl;

fn drained(rig: &mut Rig) {
    let levels = healthy();
    rig.run(2, Some(&levels));
    rig.service.start_water_change(PLAN).expect("idle");
    rig.run(u64::from(PLAN.drain_s + PLAN.settle_s) + 3, Some(&levels));
    assert_eq!(
        rig.service.status().operation.state,
        OperationState::Refilling
    );
}

fn failed(rig: &mut Rig) {
    drained(rig);
    rig.run(u64::from(DOUBT_LIMIT_S) + 1, None);
    let status = rig.service.status();
    assert_eq!(
        status.last_water_change.map(|record| record.result),
        Some(OperationResult::Aborted)
    );
    assert!(status.refill_pending);
}

fn top_off_running(rig: &Rig) -> bool {
    let status = rig.service.status();
    status.operation.kind == Some(OperationKind::TopOff)
        && status.operation.state == OperationState::Refilling
}

#[test]
fn a_cancelled_water_change_owes_no_refill() {
    let mut rig = Rig::new();
    drained(&mut rig);
    rig.service
        .cancel(OperationKind::WaterChange)
        .expect("cancelled");
    assert!(!rig.service.status().refill_pending);
}

#[test]
fn a_flood_alarm_cancels_the_debt() {
    let mut rig = Rig::new();
    drained(&mut rig);
    rig.service.observe_flood(FloodProbes {
        reservoir: false,
        sump: true,
    });
    let status = rig.service.status();
    assert_eq!(
        status.last_water_change.map(|record| record.result),
        Some(OperationResult::Aborted)
    );
    assert!(!status.refill_pending);
}

#[test]
fn a_minute_of_healthy_readings_starts_one_follow_up_top_off() {
    let mut rig = Rig::new();
    failed(&mut rig);
    let levels = healthy();

    rig.run(59, Some(&levels));
    assert!(!top_off_running(&rig));
    rig.run(1, Some(&levels));
    assert!(top_off_running(&rig));
    assert!(rig.pins()[PumpId::Makeup.index()]);
    assert!(!rig.service.status().refill_pending);

    rig.run(2, Some(&full_sump()));
    let record = rig.service.status().last_top_off.expect("recorded");
    assert!(record.follow_up);
    assert_eq!(record.result, OperationResult::SumpFull);

    rig.run(120, Some(&healthy()));
    assert!(!top_off_running(&rig));
}

#[test]
fn a_break_in_healthy_readings_restarts_the_minute() {
    let mut rig = Rig::new();
    failed(&mut rig);
    let levels = healthy();
    rig.run(30, Some(&levels));
    rig.run(1, None);
    rig.run(59, Some(&levels));
    assert!(!top_off_running(&rig));
    rig.run(1, Some(&levels));
    assert!(top_off_running(&rig));
}

#[test]
fn doubtful_readings_or_an_empty_reservoir_hold_the_follow_up() {
    let mut faulty = healthy();
    faulty.sensors[WaterLevelRole::MainTank.index()].faulty = true;
    let empty = snapshot(&[WaterLevelRole::SumpPump, WaterLevelRole::ReservoirReady]);
    for levels in [faulty, empty] {
        let mut rig = Rig::new();
        failed(&mut rig);
        rig.run(120, Some(&levels));
        assert!(!top_off_running(&rig));
        assert!(rig.service.status().refill_pending);
    }
}

#[test]
fn a_full_sump_settles_the_debt_without_pumping() {
    let mut rig = Rig::new();
    failed(&mut rig);
    rig.run(61, Some(&full_sump()));
    let status = rig.service.status();
    assert!(!status.refill_pending);
    assert_eq!(status.last_top_off, None);
    assert!(!rig.pins()[PumpId::Makeup.index()]);
}

#[test]
fn a_return_override_keeps_the_debt_for_later() {
    let mut rig = Rig::new();
    failed(&mut rig);
    rig.set_override(PumpId::Return, Some(600));
    rig.run(120, Some(&healthy()));
    assert!(!top_off_running(&rig));
    assert!(rig.service.status().refill_pending);
}

#[test]
fn the_debt_survives_a_restart() {
    let mut rig = Rig::new();
    failed(&mut rig);
    let mut restarted = Rig::build(Arc::clone(&rig.store), TestClock::synced(EPOCH + 600), None);
    assert!(restarted.service.status().refill_pending);
    restarted.run(61, Some(&healthy()));
    assert!(top_off_running(&restarted));
}

#[test]
fn the_follow_up_waits_for_a_synchronised_clock() {
    let mut rig = Rig::build(Arc::default(), TestClock::unsynced(), None);
    failed(&mut rig);
    rig.run(120, Some(&healthy()));
    assert!(!top_off_running(&rig));
    assert!(rig.service.status().refill_pending);

    rig.clock.set_epoch(Some(EPOCH));
    rig.run(61, Some(&healthy()));
    let status = rig.service.status();
    assert!(!status.refill_pending);
    assert!(status.last_top_off.is_some_and(|record| record.follow_up));
}
