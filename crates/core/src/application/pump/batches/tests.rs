use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::bench::FakeBarrel;
use crate::application::pump::fixtures::*;
use crate::application::pump::state::Activity;
use crate::application::pump::PumpTiming;
use crate::domain::floats::FloatConditions;
use crate::domain::flood::FloodProbes;
use crate::domain::pump::{
    planned_batches, Blocker, FlowRates, LevelConditions, Operation, OperationKind, OperationPlan,
    OperationRecord, OperationResult, Phase, PumpId, PumpSettingsPatch, Step, Supervision,
};
use crate::domain::reservoir::{BarrelBatch, BarrelHold};
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot};
use crate::ports::inbound::{PumpControl, StartError};
use crate::ports::outbound::{BarrelHoldSource, PumpRecord};

const BATCH_S: u32 = 720;
const CEILING_S: u32 = 14_400;

fn fill_patch() -> PumpSettingsPatch {
    PumpSettingsPatch {
        system_volume_l: Some(Some(900)),
        reservoir_ready_l: Some(Some(120)),
        flow_lph: Some(FlowRates {
            makeup: Some(600),
            drain: Some(3600),
        }),
        refill_stop_sensor: Some(Some(WaterLevelRole::SumpReturnLevel)),
        ..PumpSettingsPatch::default()
    }
}

fn empty_barrel() -> WaterLevelSnapshot {
    snapshot(&[WaterLevelRole::SumpPump])
}

fn overflowing() -> WaterLevelSnapshot {
    snapshot(&[
        WaterLevelRole::SumpPump,
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
        WaterLevelRole::MainTank,
    ])
}

fn sump_high() -> WaterLevelSnapshot {
    snapshot(&[
        WaterLevelRole::SumpPump,
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
        WaterLevelRole::SumpMechanical,
    ])
}

fn running(service: &Service) -> Option<(Phase, u32, u32)> {
    match &service.lock().activity {
        Activity::Running(operation) => {
            Some((operation.phase, operation.batch, operation.planned_batches))
        }
        _ => None,
    }
}

fn last_full_fill(service: &Service) -> Option<OperationRecord> {
    service.lock().last.full_fill
}

fn set_barrel(barrel: &FakeBarrel, batch: BarrelBatch) {
    *barrel.batch.lock().unwrap() = batch;
}

fn drained_rig_on(store: Arc<VolatilePumpStore>) -> (Rig, Arc<FakeBarrel>) {
    let barrel = Arc::new(FakeBarrel::default());
    let mut rig =
        Rig::build(store, TestClock::synced(EPOCH), None).with_barrel(Arc::clone(&barrel));
    rig.service.apply_settings(fill_patch()).expect("valid");
    let _ = rig.service.set_drained(true);
    rig.tick(Some(&low_sump()));
    (rig, barrel)
}

fn drained_rig() -> (Rig, Arc<FakeBarrel>) {
    drained_rig_on(Arc::new(VolatilePumpStore::default()))
}

fn shrink_system(rig: &Rig) {
    rig.service
        .apply_settings(PumpSettingsPatch {
            system_volume_l: Some(Some(120)),
            ..PumpSettingsPatch::default()
        })
        .expect("valid");
}

fn to_barrel_filling(rig: &mut Rig) {
    rig.run(5, Some(&low_sump()));
    rig.run(30, Some(&empty_barrel()));
    assert_eq!(
        running(&rig.service).map(|run| run.0),
        Some(Phase::BarrelFilling)
    );
}

#[test]
fn planned_batches_rounds_up_plus_two() {
    assert_eq!(planned_batches(900, 120), 10);
    assert_eq!(planned_batches(960, 120), 10);
    assert_eq!(planned_batches(961, 120), 11);
    assert_eq!(planned_batches(120, 120), 3);
}

#[test]
fn the_barrel_phase_ceiling_is_four_hours() {
    assert_eq!(
        PumpTiming::BARREL_PHASE_CEILING,
        Duration::from_secs(u64::from(CEILING_S))
    );
}

#[test]
fn full_fill_refused_unless_drained_or_forced() {
    let (service, _store) = service_and_store();
    service.apply_settings(fill_patch()).expect("valid");
    observe(&service, Some(HEALTHY));

    assert!(matches!(
        service.start_full_fill(false),
        Err(StartError::Invalid(_))
    ));
    assert!(matches!(
        service.start_full_fill(true),
        Err(StartError::Invalid(_))
    ));

    let low = LevelConditions {
        sump_low: true,
        ..HEALTHY
    };
    observe(&service, Some(low));
    assert!(matches!(
        service.start_full_fill(false),
        Err(StartError::Invalid(_))
    ));
    assert_eq!(service.start_full_fill(true), Ok(()));
    assert!(service.system_drained());
    service.cancel(OperationKind::FullFill).expect("cancelled");

    service.set_drained(true).expect("stored");
    observe(&service, Some(HEALTHY));
    assert_eq!(service.start_full_fill(false), Ok(()));
    assert_eq!(
        service.status().operation.kind,
        Some(OperationKind::FullFill)
    );
}

#[test]
fn full_fill_refused_without_volume_reservoir_or_makeup_flow() {
    for patch in [
        PumpSettingsPatch {
            system_volume_l: Some(None),
            ..fill_patch()
        },
        PumpSettingsPatch {
            reservoir_ready_l: Some(None),
            ..fill_patch()
        },
        PumpSettingsPatch {
            flow_lph: Some(FlowRates {
                makeup: None,
                drain: Some(3600),
            }),
            ..fill_patch()
        },
    ] {
        let (service, _store) = service_and_store();
        service.apply_settings(patch).expect("valid");
        service.set_drained(true).expect("stored");
        observe(&service, Some(HEALTHY));

        assert!(matches!(
            service.start_full_fill(false),
            Err(StartError::Invalid(_))
        ));
        assert_eq!(service.status().operation.kind, None);
    }
}

#[test]
fn full_fill_shares_the_safety_refusals() {
    let (service, _store) = service_and_store();
    service.apply_settings(fill_patch()).expect("valid");
    service.set_drained(true).expect("stored");

    assert_eq!(
        service.start_full_fill(false),
        Err(StartError::Blocked(Blocker::LevelsUnavailable))
    );

    observe(
        &service,
        Some(LevelConditions {
            tank_overflow: true,
            ..HEALTHY
        }),
    );
    assert_eq!(
        service.start_full_fill(false),
        Err(StartError::Blocked(Blocker::TankOverflow))
    );

    observe(
        &service,
        Some(LevelConditions {
            reservoir_ready: false,
            sump_low: true,
            ..HEALTHY
        }),
    );
    service
        .set_override(PumpId::Return, Some(600))
        .expect("override");
    assert_eq!(
        service.start_full_fill(false),
        Err(StartError::Blocked(Blocker::ReturnOff))
    );
    service.clear_override(PumpId::Return).expect("cleared");

    assert_eq!(service.start_full_fill(false), Ok(()));
    assert_eq!(service.start_full_fill(false), Err(StartError::Conflict));
}

#[test]
fn batch_pump_ends_when_reservoir_empty_then_barrel_filling_starts() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 1, 10)));

    rig.run(5, Some(&low_sump()));
    assert_eq!(rig.pins(), [false, false, true, false]);
    let status = rig.service.status();
    assert_eq!(
        status.channels.return_pump.blocked_by,
        Some(Blocker::SumpLow)
    );
    assert_eq!(status.channels.uv.blocked_by, Some(Blocker::SystemDrained));

    rig.run(31, Some(&healthy()));
    assert_eq!(rig.pins(), [true, false, true, false]);

    rig.run(29, Some(&empty_barrel()));
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 1, 10)));
    assert!(!rig.pins()[PumpId::Makeup.index()]);

    rig.run(1, Some(&empty_barrel()));
    assert_eq!(running(&rig.service), Some((Phase::BarrelFilling, 1, 10)));
    assert_eq!(rig.pins(), [false; 4]);
    assert_eq!(
        rig.service.status().channels.return_pump.blocked_by,
        Some(Blocker::SystemDrained)
    );
    assert!(rig.service.system_drained());
}

#[test]
fn a_flickering_reservoir_reserve_does_not_end_the_batch() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(20, Some(&empty_barrel()));
    rig.run(1, Some(&healthy()));
    rig.run(29, Some(&empty_barrel()));
    assert_eq!(
        running(&rig.service).map(|run| run.0),
        Some(Phase::BatchPumping)
    );
}

#[test]
fn barrel_filling_grants_inlets_and_keeps_makeup_off() {
    let (mut rig, barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    assert_eq!(rig.service.barrel_hold(), BarrelHold::WaterOperation);
    to_barrel_filling(&mut rig);
    assert_eq!(rig.service.barrel_hold(), BarrelHold::Granted);

    rig.run(600, Some(&healthy()));
    assert_eq!(running(&rig.service), Some((Phase::BarrelFilling, 1, 10)));
    assert!(!rig.pins()[PumpId::Makeup.index()]);
    assert_eq!(rig.service.barrel_hold(), BarrelHold::Granted);

    set_barrel(&barrel, BarrelBatch::Ready);
    rig.run(1, Some(&low_sump()));
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 2, 10)));
    assert_eq!(rig.service.barrel_hold(), BarrelHold::WaterOperation);
    assert!(rig.pins()[PumpId::Makeup.index()]);
}

#[test]
fn a_ready_barrel_waits_for_the_reservoir_ready_sensor() {
    let (mut rig, barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    to_barrel_filling(&mut rig);

    set_barrel(&barrel, BarrelBatch::Ready);
    rig.run(10, Some(&empty_barrel()));
    assert_eq!(
        running(&rig.service).map(|run| run.0),
        Some(Phase::BarrelFilling)
    );
}

#[test]
fn a_failed_barrel_aborts_the_fill_and_stays_drained() {
    let (mut rig, barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    to_barrel_filling(&mut rig);

    set_barrel(&barrel, BarrelBatch::Failed);
    rig.run(1, Some(&healthy()));

    assert_eq!(running(&rig.service), None);
    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::Aborted);
    assert!(rig.service.system_drained());
}

#[test]
fn fill_completes_on_refill_stop_sensor_after_pump_ran() {
    let (mut rig, _barrel) = drained_rig();
    shrink_system(&rig);
    rig.service.start_full_fill(false).expect("drained");

    rig.run(5, Some(&full_sump()));
    assert_eq!(
        running(&rig.service).map(|run| run.0),
        Some(Phase::BatchPumping)
    );
    assert!(!rig.pins()[PumpId::Makeup.index()]);

    rig.run(400, Some(&healthy()));
    assert!(rig.pins()[PumpId::Makeup.index()]);
    rig.run(1, Some(&full_sump()));

    assert_eq!(running(&rig.service), None);
    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.kind, OperationKind::FullFill);
    assert_eq!(record.result, OperationResult::SumpFull);
    assert!(record.refill_ran_s > 0);
    assert!(!rig.service.system_drained());
    assert!(rig.store.get(PumpRecord::Drained).is_none());
    assert!(rig.service.lock().last.water_change.is_none());
}

#[test]
fn fill_ends_refill_timeout_when_batch_budget_exceeded_and_stays_drained() {
    let (mut rig, barrel) = drained_rig();
    set_barrel(&barrel, BarrelBatch::Ready);
    rig.service.start_full_fill(false).expect("drained");
    rig.run(1, Some(&low_sump()));

    for batch in 1..10 {
        assert_eq!(
            running(&rig.service),
            Some((Phase::BatchPumping, batch, 10))
        );
        rig.run(30, Some(&empty_barrel()));
        assert_eq!(
            running(&rig.service),
            Some((Phase::BarrelFilling, batch, 10))
        );
        rig.run(1, Some(&healthy()));
    }
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 10, 10)));
    rig.run(30, Some(&empty_barrel()));

    assert_eq!(running(&rig.service), None);
    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::RefillTimeout);
    assert!(rig.service.system_drained());
    assert_eq!(rig.pins(), [false; 4]);
}

fn fill_operation(planned: u32) -> Operation {
    Operation::start_full_fill(
        OperationPlan::full_fill_for(BATCH_S, CEILING_S),
        Some(EPOCH),
        planned,
    )
}

fn step(operation: &mut Operation, wall_ms: u64, levels: LevelConditions) -> Step {
    operation.advance_batch(
        0,
        wall_ms,
        Some(levels),
        FloatConditions::default(),
        BarrelBatch::Waiting,
        false,
    )
}

const EMPTY: LevelConditions = LevelConditions {
    reservoir_empty: true,
    reservoir_ready: false,
    ..HEALTHY
};

#[test]
fn the_pump_phase_times_out_after_twice_the_expected_time() {
    let mut operation = fill_operation(10);
    assert_eq!(step(&mut operation, 1_440_000, HEALTHY), Step::Continue);
    assert_eq!(
        step(&mut operation, 1000, HEALTHY),
        Step::Finished(OperationResult::RefillTimeout)
    );
}

#[test]
fn the_barrel_phase_times_out_at_the_ceiling() {
    let mut operation = fill_operation(10);
    assert_eq!(step(&mut operation, 30_000, EMPTY), Step::PhaseChanged);
    assert_eq!(operation.phase, Phase::BarrelFilling);

    assert_eq!(
        step(&mut operation, u64::from(CEILING_S) * 1000, EMPTY),
        Step::Continue
    );
    assert_eq!(
        step(&mut operation, 1000, EMPTY),
        Step::Finished(OperationResult::RefillTimeout)
    );
}

#[test]
fn the_total_budget_ends_the_fill() {
    let mut operation = fill_operation(2);
    let budget_ms = 2 * (1440 + u64::from(CEILING_S)) * 1000;
    operation.refill_wall_ms = budget_ms - 1000;
    assert_eq!(step(&mut operation, 1000, HEALTHY), Step::Continue);
    assert_eq!(
        step(&mut operation, 1000, HEALTHY),
        Step::Finished(OperationResult::RefillTimeout)
    );
}

#[test]
fn fill_aborts_on_flood_and_stays_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));
    assert!(rig.pins()[PumpId::Makeup.index()]);

    rig.service.observe_flood(FloodProbes {
        reservoir: false,
        sump: true,
    });
    rig.run(1, Some(&healthy()));

    assert_eq!(running(&rig.service), None);
    assert_eq!(rig.pins(), [false; 4]);
    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::Aborted);
    assert!(rig.service.system_drained());
}

#[test]
fn completed_fill_clears_drained() {
    let (mut rig, _barrel) = drained_rig();
    shrink_system(&rig);
    rig.service.start_full_fill(false).expect("drained");
    rig.run(400, Some(&healthy()));
    rig.run(1, Some(&overflowing()));

    assert_eq!(running(&rig.service), None);
    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::Overflow);
    assert!(!rig.service.system_drained());
    assert!(rig.store.get(PumpRecord::Drained).is_none());

    rig.run(31, Some(&healthy()));
    assert!(rig.pins()[PumpId::Return.index()]);
}

#[test]
fn a_high_sump_ends_overflow_but_keeps_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));
    rig.run(1, Some(&sump_high()));

    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::Overflow);
    assert!(rig.service.system_drained());
}

#[test]
fn a_cancelled_fill_keeps_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));
    rig.service
        .cancel(OperationKind::FullFill)
        .expect("cancelled");

    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::Aborted);
    assert!(rig.service.system_drained());
}

#[test]
fn a_completed_fill_keeps_drained_when_the_flag_cannot_be_erased() {
    let store = Arc::new(VolatilePumpStore::default());
    store.fail_reads(PumpRecord::Drained, true);
    let (mut rig, _barrel) = drained_rig_on(store);
    assert!(rig.service.system_drained());
    shrink_system(&rig);
    rig.service.start_full_fill(false).expect("drained");
    rig.run(400, Some(&healthy()));
    rig.run(1, Some(&full_sump()));

    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::SumpFull);
    assert!(rig.service.system_drained());
}

#[test]
fn fill_resumes_after_reboot_with_batch_counter() {
    let store = Arc::new(VolatilePumpStore::default());
    {
        let (mut rig, barrel) = drained_rig_on(Arc::clone(&store));
        rig.service.start_full_fill(false).expect("drained");
        to_barrel_filling(&mut rig);
        set_barrel(&barrel, BarrelBatch::Ready);
        rig.run(1, Some(&healthy()));
        rig.run(5, Some(&healthy()));
        assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 2, 10)));
        assert!(rig.service.checkpoint());
    }

    let barrel = Arc::new(FakeBarrel::default());
    let mut rig =
        Rig::build(store, TestClock::synced(EPOCH + 60), None).with_barrel(Arc::clone(&barrel));
    assert!(rig.service.system_drained());
    assert_eq!(rig.service.barrel_hold(), BarrelHold::WaterOperation);

    rig.tick(Some(&healthy()));
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 2, 10)));
    assert!(rig.pins()[PumpId::Makeup.index()]);

    rig.run(30, Some(&empty_barrel()));
    assert_eq!(running(&rig.service), Some((Phase::BarrelFilling, 2, 10)));
    assert_eq!(rig.service.barrel_hold(), BarrelHold::Granted);
}

#[test]
fn a_resumed_fill_rechecks_safety_first() {
    let store = Arc::new(VolatilePumpStore::default());
    {
        let (mut rig, _barrel) = drained_rig_on(Arc::clone(&store));
        rig.service.start_full_fill(false).expect("drained");
        rig.run(5, Some(&healthy()));
        assert!(rig.service.checkpoint());
    }

    let mut rig = Rig::build(store, TestClock::synced(EPOCH + 60), None);
    rig.tick(Some(&sump_high()));
    assert_eq!(running(&rig.service), None);
    assert!(!rig.pins()[PumpId::Makeup.index()]);
}

#[test]
fn a_running_full_fill_lifts_makeup_and_return_exceptions_only_while_pumping() {
    let (service, _store) = service_and_store();
    service.apply_settings(fill_patch()).expect("valid");
    service.set_drained(true).expect("stored");
    let low = LevelConditions {
        sump_low: true,
        ..HEALTHY
    };
    observe(&service, Some(low));

    let idle = service.observe(Some(low), Duration::from_secs(1), Instant::now());
    assert!(!idle.makeup_allowed_when_drained);
    assert!(!idle.return_allowed_when_drained);

    service.start_full_fill(false).expect("drained");
    let pumping = service.observe(Some(low), Duration::from_secs(1), Instant::now());
    assert_eq!(pumping.phase, Some(Phase::BatchPumping));
    assert!(pumping.makeup_allowed_when_drained);
    assert!(pumping.return_allowed_when_drained);
    assert!(!pumping.drain_allowed_when_drained);

    let barrel = service.observe(
        Some(LevelConditions {
            reservoir_empty: true,
            ..low
        }),
        Duration::from_secs(30),
        Instant::now(),
    );
    assert_eq!(barrel.phase, Some(Phase::BarrelFilling));
    assert!(barrel.makeup_allowed_when_drained);
    assert!(!barrel.return_allowed_when_drained);
}

fn with_faulty(mut levels: WaterLevelSnapshot, role: WaterLevelRole) -> WaterLevelSnapshot {
    levels.sensors[role.index()].faulty = true;
    levels
}

fn contradicted_refill_stop() -> WaterLevelSnapshot {
    snapshot(&[
        WaterLevelRole::SumpReturnLevel,
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
    ])
}

fn assert_aborted_and_drained(rig: &Rig, result: OperationResult) {
    assert_eq!(running(&rig.service), None);
    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, result);
    assert!(rig.service.system_drained());
    assert!(rig.store.get(PumpRecord::Drained).is_some());
}

#[test]
fn a_contradicted_refill_stop_sensor_never_clears_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));
    assert!(rig.pins()[PumpId::Makeup.index()]);

    rig.run(29, Some(&contradicted_refill_stop()));
    assert!(running(&rig.service).is_some());
    assert!(rig.service.system_drained());
    rig.run(1, Some(&contradicted_refill_stop()));

    assert_aborted_and_drained(&rig, OperationResult::Aborted);
}

#[test]
fn a_faulty_refill_stop_sensor_never_clears_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));

    let faulty = with_faulty(healthy(), WaterLevelRole::SumpReturnLevel);
    rig.run(29, Some(&faulty));
    assert!(running(&rig.service).is_some());
    assert!(rig.service.system_drained());
    rig.run(1, Some(&faulty));

    assert_aborted_and_drained(&rig, OperationResult::Aborted);
}

#[test]
fn a_faulty_main_tank_with_a_high_sump_keeps_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));
    rig.run(1, Some(&with_faulty(sump_high(), WaterLevelRole::MainTank)));

    assert_aborted_and_drained(&rig, OperationResult::Overflow);
}

#[test]
fn supervision_unavailable_aborts_a_pumping_fill_after_30_s() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));

    rig.service.set_supervision(Supervision::Unavailable);
    rig.run(29, Some(&healthy()));
    assert!(running(&rig.service).is_some());
    rig.run(1, Some(&healthy()));

    assert_aborted_and_drained(&rig, OperationResult::Aborted);
}

#[test]
fn supervision_unavailable_aborts_a_barrel_filling_fill_after_30_s() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    to_barrel_filling(&mut rig);

    rig.service.set_supervision(Supervision::Unavailable);
    rig.run(29, Some(&healthy()));
    assert!(running(&rig.service).is_some());
    rig.run(1, Some(&healthy()));

    assert_aborted_and_drained(&rig, OperationResult::Aborted);
}

#[test]
fn a_stuck_makeup_keeps_the_barrel_held() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));
    assert!(rig.pins()[PumpId::Makeup.index()]);

    *rig.outputs.failing.lock().unwrap() = Some(PumpId::Makeup);
    rig.run(30, Some(&empty_barrel()));
    assert_eq!(
        running(&rig.service).map(|run| run.0),
        Some(Phase::BarrelFilling)
    );
    assert_eq!(rig.service.barrel_hold(), BarrelHold::WaterOperation);

    *rig.outputs.failing.lock().unwrap() = None;
    rig.run(1, Some(&empty_barrel()));
    rig.run(1, Some(&empty_barrel()));
    assert_eq!(rig.service.barrel_hold(), BarrelHold::Granted);
}

#[test]
fn a_high_sump_while_the_barrel_fills_ends_overflow_and_keeps_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    to_barrel_filling(&mut rig);
    rig.run(1, Some(&sump_high()));

    assert_aborted_and_drained(&rig, OperationResult::Overflow);
}

#[test]
fn a_tank_overflow_while_the_barrel_fills_keeps_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    to_barrel_filling(&mut rig);
    rig.run(1, Some(&overflowing()));

    assert_aborted_and_drained(&rig, OperationResult::Overflow);
}

#[test]
fn the_last_batch_ends_without_waiting_for_the_barrel() {
    let (mut rig, barrel) = drained_rig();
    set_barrel(&barrel, BarrelBatch::Ready);
    rig.service.start_full_fill(false).expect("drained");
    rig.run(1, Some(&low_sump()));
    for _ in 1..10 {
        rig.run(30, Some(&empty_barrel()));
        rig.run(1, Some(&healthy()));
    }
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 10, 10)));

    rig.run(30, Some(&empty_barrel()));
    assert_aborted_and_drained(&rig, OperationResult::RefillTimeout);
}

fn next_batch(rig: &mut Rig) {
    rig.run(30, Some(&empty_barrel()));
    rig.run(1, Some(&healthy()));
}

#[test]
fn a_refill_stop_reading_before_the_batch_pumped_does_not_finish() {
    let (mut rig, barrel) = drained_rig();
    set_barrel(&barrel, BarrelBatch::Ready);
    shrink_system(&rig);
    rig.service.start_full_fill(false).expect("drained");
    rig.run(5, Some(&healthy()));
    rig.run(30, Some(&empty_barrel()));
    rig.run(1, Some(&full_sump()));
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 2, 3)));

    rig.run(5, Some(&full_sump()));
    assert_eq!(running(&rig.service), Some((Phase::BatchPumping, 2, 3)));
    assert!(!rig.pins()[PumpId::Makeup.index()]);

    rig.run(400, Some(&healthy()));
    rig.run(1, Some(&full_sump()));
    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::SumpFull);
    assert!(!rig.service.system_drained());
}

#[test]
fn a_900_litre_system_fills_in_eight_batches() {
    let (mut rig, barrel) = drained_rig();
    set_barrel(&barrel, BarrelBatch::Ready);
    rig.service.start_full_fill(false).expect("drained");
    for batch in 1..8 {
        rig.run(400, Some(&healthy()));
        assert_eq!(
            running(&rig.service),
            Some((Phase::BatchPumping, batch, 10))
        );
        next_batch(&mut rig);
    }
    rig.run(400, Some(&healthy()));
    rig.run(1, Some(&full_sump()));

    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::SumpFull);
    assert!(record.refill_ran_s >= 8 * 399);
    assert!(!rig.service.system_drained());
    assert!(rig.store.get(PumpRecord::Drained).is_none());
}

#[test]
fn a_full_sump_after_little_water_does_not_clear_drained() {
    let (mut rig, _barrel) = drained_rig();
    rig.service.start_full_fill(false).expect("drained");
    rig.run(10, Some(&healthy()));
    rig.run(1, Some(&full_sump()));

    let record = last_full_fill(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::Incomplete);
    assert!(rig.service.system_drained());
    assert!(rig.store.get(PumpRecord::Drained).is_some());
}
