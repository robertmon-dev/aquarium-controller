use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::*;
use crate::domain::floats::FloatRole;
use crate::domain::pump::{
    Blocker, FlowRates, LevelConditions, OperationKind, OperationRecord, OperationResult,
    OperationState, Phase, PumpId, PumpSettingsPatch,
};
use crate::ports::inbound::{CancelError, PumpControl, StartError};
use crate::ports::outbound::PumpRecord;

const HOUR: u64 = 3600;

fn drain_patch(volume_l: Option<u32>, drain_lph: Option<u32>) -> PumpSettingsPatch {
    PumpSettingsPatch {
        system_volume_l: Some(volume_l),
        flow_lph: Some(FlowRates {
            makeup: Some(600),
            drain: drain_lph,
        }),
        ..PumpSettingsPatch::default()
    }
}

fn configure(service: &Service) {
    service
        .apply_settings(drain_patch(Some(100), Some(3600)))
        .expect("valid");
}

fn last_full_drain(service: &Service) -> Option<OperationRecord> {
    service.lock().last.full_drain
}

fn running_kind(service: &Service) -> Option<OperationKind> {
    service.status().operation.kind
}

#[test]
fn full_drain_start_sets_drained_before_pump_runs() {
    let mut rig = Rig::new();
    configure(&rig.service);
    rig.tick(Some(&healthy()));
    assert!(!rig.service.system_drained());

    assert_eq!(rig.service.start_full_drain(), Ok(()));

    assert!(rig.service.system_drained());
    assert_eq!(
        rig.store.get(PumpRecord::Drained).as_deref(),
        Some(&b"true"[..])
    );
    assert!(!rig.pins()[PumpId::Drain.index()], "no tick ran yet");
    let status = rig.service.status();
    assert_eq!(status.operation.kind, Some(OperationKind::FullDrain));
    assert_eq!(status.operation.state, OperationState::Draining);

    rig.run(1, Some(&healthy()));
    assert_eq!(rig.pins(), [false, false, false, true]);
}

#[test]
fn full_drain_is_not_started_when_the_drained_flag_cannot_be_stored() {
    let store = Arc::new(VolatilePumpStore::default());
    store.fail_reads(PumpRecord::Drained, true);
    let service = service_on(&store, TestClock::synced(EPOCH));
    configure(&service);
    observe(&service, Some(HEALTHY));

    assert!(matches!(
        service.start_full_drain(),
        Err(StartError::NotPersisted(_))
    ));
    assert_eq!(running_kind(&service), None);
    assert!(store.get(PumpRecord::Checkpoint).is_none());
    assert!(service.system_drained());
    assert!(service.lock().pending.drained);
}

#[test]
fn full_drain_refused_while_the_tank_overflows() {
    let (service, store) = service_and_store();
    configure(&service);
    observe(
        &service,
        Some(LevelConditions {
            tank_overflow: true,
            ..HEALTHY
        }),
    );

    assert_eq!(
        service.start_full_drain(),
        Err(StartError::Blocked(Blocker::TankOverflow))
    );
    assert!(!service.system_drained());
    assert!(store.get(PumpRecord::Drained).is_none());
}

#[test]
fn a_refused_full_drain_leaves_the_system_undrained() {
    let (service, store) = service_and_store();
    configure(&service);

    assert_eq!(
        service.start_full_drain(),
        Err(StartError::Blocked(Blocker::LevelsUnavailable))
    );
    observe(&service, Some(HEALTHY));
    service.start_top_off(60).expect("idle");
    assert_eq!(service.start_full_drain(), Err(StartError::Conflict));

    assert!(!service.system_drained());
    assert!(store.get(PumpRecord::Drained).is_none());
}

#[test]
fn full_drain_refused_without_system_volume_or_drain_flow() {
    let (service, _store) = service_and_store();
    observe(&service, Some(HEALTHY));

    assert!(matches!(
        service.start_full_drain(),
        Err(StartError::Invalid(_))
    ));

    service
        .apply_settings(drain_patch(Some(100), None))
        .expect("valid");
    assert!(matches!(
        service.start_full_drain(),
        Err(StartError::Invalid(_))
    ));

    service
        .apply_settings(drain_patch(None, Some(3600)))
        .expect("valid");
    assert!(matches!(
        service.start_full_drain(),
        Err(StartError::Invalid(_))
    ));

    assert!(!service.system_drained());
    assert_eq!(running_kind(&service), None);
}

#[test]
fn full_drain_ignores_the_reservoir_and_sump_buffer() {
    let (service, _store) = service_and_store();
    configure(&service);
    service
        .apply_settings(PumpSettingsPatch {
            reservoir_ready_l: Some(Some(1)),
            sump_buffer_l: Some(Some(1)),
            ..PumpSettingsPatch::default()
        })
        .expect("valid");
    observe(
        &service,
        Some(LevelConditions {
            reservoir_ready: false,
            reservoir_empty: true,
            ..HEALTHY
        }),
    );

    assert_eq!(service.start_full_drain(), Ok(()));
}

#[test]
fn full_drain_pauses_on_a_dry_sump_and_ends_emptied_when_it_stays_dry() {
    let mut rig = Rig::new();
    configure(&rig.service);
    rig.tick(Some(&healthy()));
    rig.service.start_full_drain().expect("idle");
    rig.run(20, Some(&healthy()));
    assert_eq!(rig.pins(), [false, false, false, true]);

    let dry = low_sump();
    rig.run(29, Some(&dry));
    assert_eq!(running_kind(&rig.service), Some(OperationKind::FullDrain));
    assert!(
        rig.pins()[PumpId::Drain.index()],
        "a dry sump_pump sensor alone does not stop the drain"
    );

    rig.run(1, Some(&dry));
    assert_eq!(rig.pins(), [false, false, false, false]);
    rig.run(890, Some(&dry));
    assert_eq!(running_kind(&rig.service), Some(OperationKind::FullDrain));

    rig.run(11, Some(&dry));
    assert_eq!(running_kind(&rig.service), None);
    assert_eq!(rig.pins(), [false, false, false, false]);
    let record = last_full_drain(&rig.service).expect("recorded");
    assert_eq!(record.kind, OperationKind::FullDrain);
    assert_eq!(record.result, OperationResult::Emptied);
    assert_eq!(record.drain_ran_s, 49);
    assert!(
        rig.service.system_drained(),
        "emptied keeps the system drained"
    );
    assert_eq!(
        rig.service
            .status()
            .last_water_change
            .map(|record| record.result),
        None,
        "a full drain is not a water change"
    );
}

#[test]
fn full_drain_ends_emptied_after_the_sump_minimum_float_holds() {
    let mut rig = Rig::new();
    let floats = rig.fit_floats();
    configure(&rig.service);
    let levels = healthy();
    rig.run_floats(&floats, 2, Some(&levels), &[]);
    rig.service.start_full_drain().expect("idle");
    rig.run_floats(&floats, 5, Some(&levels), &[]);
    assert_eq!(rig.pins(), [false, false, false, true]);

    rig.run_floats(&floats, 29, Some(&levels), &[FloatRole::SumpMin]);
    assert!(!rig.pins()[PumpId::Drain.index()]);
    assert_eq!(running_kind(&rig.service), Some(OperationKind::FullDrain));

    rig.run_floats(&floats, 1, Some(&levels), &[FloatRole::SumpMin]);
    rig.run_floats(&floats, 901, Some(&levels), &[FloatRole::SumpMin]);
    assert_eq!(
        last_full_drain(&rig.service).map(|record| record.result),
        Some(OperationResult::Emptied)
    );
}

#[test]
fn a_sump_refilled_by_the_hose_starts_the_drain_pump_again() {
    let mut rig = Rig::new();
    configure(&rig.service);
    rig.tick(Some(&healthy()));
    rig.service.start_full_drain().expect("idle");
    rig.run(5, Some(&healthy()));
    rig.run(30, Some(&low_sump()));
    assert!(!rig.pins()[PumpId::Drain.index()]);

    rig.run(119, Some(&healthy()));
    assert!(!rig.pins()[PumpId::Drain.index()]);
    rig.run(3, Some(&healthy()));
    assert!(rig.pins()[PumpId::Drain.index()]);
    assert!(!rig.pins()[PumpId::Return.index()]);
}

#[test]
fn full_drain_times_out_as_drain_timeout_after_1_5x_estimate() {
    let mut rig = Rig::new();
    configure(&rig.service);
    let levels = healthy();
    rig.tick(Some(&levels));
    rig.service.start_full_drain().expect("idle");

    rig.run(151, Some(&levels));
    assert_eq!(running_kind(&rig.service), Some(OperationKind::FullDrain));

    rig.run(1, Some(&levels));
    assert_eq!(running_kind(&rig.service), None);
    assert_eq!(
        last_full_drain(&rig.service).map(|record| record.result),
        Some(OperationResult::DrainTimeout)
    );
    assert!(rig.service.system_drained());
    assert_eq!(rig.pins(), [false, false, false, false]);
}

#[test]
fn full_drain_does_not_apply_min_water_change_gap() {
    let clock = TestClock::synced(EPOCH);
    let service = service_on(&Arc::new(VolatilePumpStore::default()), Arc::clone(&clock));
    configure(&service);
    observe(&service, Some(HEALTHY));

    service.start_full_drain().expect("idle");
    observe(&service, Some(HEALTHY));
    service.record(PumpId::Drain, true, None, None);
    service.observe(Some(HEALTHY), Duration::from_secs(5), Instant::now());
    service.cancel(OperationKind::FullDrain).expect("cancelled");
    assert_eq!(
        last_full_drain(&service).map(|record| (record.started_at, record.drain_ran_s)),
        Some((Some(EPOCH), 5))
    );

    clock.advance(HOUR);
    service.set_drained(false).expect("erased");
    observe(&service, Some(HEALTHY));
    assert_eq!(
        service.start_water_change(PLAN),
        Ok(()),
        "a full drain does not start the water-change gap"
    );
    service.record(PumpId::Drain, true, None, None);
    service.observe(Some(HEALTHY), Duration::from_secs(1), Instant::now());
    service
        .cancel(OperationKind::WaterChange)
        .expect("cancelled");

    clock.advance(HOUR);
    assert_eq!(
        service.start_water_change(PLAN),
        Err(StartError::Blocked(Blocker::RecentWaterChange))
    );
    assert_eq!(service.start_full_drain(), Ok(()));
}

#[test]
fn full_drain_survives_reboot_and_resumes() {
    let store = Arc::new(VolatilePumpStore::default());
    let levels = healthy();
    {
        let mut rig = Rig::build(Arc::clone(&store), TestClock::synced(EPOCH), None);
        configure(&rig.service);
        rig.tick(Some(&levels));
        rig.service.start_full_drain().expect("idle");
        rig.run(10, Some(&levels));
        assert!(rig.service.checkpoint());
    }

    let mut rig = Rig::build(store, TestClock::synced(EPOCH + 30), None);
    assert!(rig.service.system_drained());
    assert_eq!(
        rig.service.status().operation.state,
        OperationState::Resuming
    );

    rig.tick(Some(&levels));
    assert_eq!(rig.pins(), [false, false, false, true]);
    assert_eq!(rig.service.lock().phase(), Some(Phase::Emptying));

    let dry = low_sump();
    rig.run(29, Some(&dry));
    assert_eq!(running_kind(&rig.service), Some(OperationKind::FullDrain));
    assert!(!rig.pins()[PumpId::Return.index()]);
    rig.run(902, Some(&dry));

    let record = last_full_drain(&rig.service).expect("recorded");
    assert_eq!(record.result, OperationResult::Emptied);
    assert!(record.resumed);
    assert!(rig.service.system_drained());
}

#[test]
fn a_resumed_full_drain_restarts_the_sump_minimum_debounce() {
    let store = Arc::new(VolatilePumpStore::default());
    let dry = low_sump();
    {
        let mut rig = Rig::build(Arc::clone(&store), TestClock::synced(EPOCH), None);
        configure(&rig.service);
        rig.tick(Some(&healthy()));
        rig.service.start_full_drain().expect("idle");
        rig.run(25, Some(&dry));
        assert!(rig.service.checkpoint());
    }

    let mut rig = Rig::build(store, TestClock::synced(EPOCH + 30), None);
    rig.tick(Some(&dry));
    rig.run(29, Some(&dry));
    assert_eq!(running_kind(&rig.service), Some(OperationKind::FullDrain));
    rig.run(902, Some(&dry));
    assert_eq!(
        last_full_drain(&rig.service).map(|record| record.result),
        Some(OperationResult::Emptied)
    );
}

#[test]
fn cancelled_full_drain_keeps_drained() {
    let (service, store) = service_and_store();
    configure(&service);
    observe(&service, Some(HEALTHY));
    service.start_full_drain().expect("idle");

    assert_eq!(service.cancel(OperationKind::FullDrain), Ok(()));

    assert!(service.system_drained());
    assert_eq!(
        store.get(PumpRecord::Drained).as_deref(),
        Some(&b"true"[..])
    );
    assert_eq!(
        last_full_drain(&service).map(|record| record.result),
        Some(OperationResult::Aborted)
    );
}

#[test]
fn a_drained_system_accepts_another_full_drain() {
    let (service, _store) = service_and_store();
    configure(&service);
    observe(&service, Some(HEALTHY));
    service.start_full_drain().expect("idle");
    service.cancel(OperationKind::FullDrain).expect("cancelled");

    assert_eq!(service.start_full_drain(), Ok(()));
}

#[test]
fn clearing_the_drained_state_is_refused_while_an_operation_is_active() {
    let (service, store) = service_and_store();
    configure(&service);
    observe(&service, Some(HEALTHY));
    service.start_full_drain().expect("idle");

    assert_eq!(service.clear_drained(), Err(CancelError::Conflict));
    assert!(service.system_drained());

    service.cancel(OperationKind::FullDrain).expect("cancelled");
    assert_eq!(service.clear_drained(), Ok(()));
    assert!(!service.system_drained());
    assert!(store.get(PumpRecord::Drained).is_none());
}

#[test]
fn a_finished_full_drain_survives_a_restart_in_its_own_history_slot() {
    let (service, store) = service_and_store();
    configure(&service);
    observe(&service, Some(HEALTHY));
    service.start_full_drain().expect("idle");
    service.cancel(OperationKind::FullDrain).expect("cancelled");

    let reloaded = service_on(&store, TestClock::synced(EPOCH + 60));
    assert_eq!(
        last_full_drain(&reloaded).map(|record| (record.kind, record.result)),
        Some((OperationKind::FullDrain, OperationResult::Aborted))
    );
    assert_eq!(reloaded.status().last_water_change, None);
}

#[test]
fn unreadable_floats_refuse_a_full_drain() {
    let mut rig = Rig::new();
    let _floats = rig.fit_floats();
    configure(&rig.service);
    rig.run(2, Some(&healthy()));

    assert_eq!(
        rig.service.start_full_drain(),
        Err(StartError::Blocked(Blocker::FloatsUnavailable))
    );
    assert!(!rig.service.system_drained());
}

#[test]
fn a_drained_system_refuses_to_resume_an_ordinary_operation() {
    let (service, _store) = service_and_store();
    observe(&service, Some(HEALTHY));
    service.start_water_change(PLAN).expect("idle");
    {
        let mut state = service.lock();
        let crate::application::pump::state::Activity::Running(operation) = std::mem::replace(
            &mut state.activity,
            crate::application::pump::state::Activity::Idle,
        ) else {
            panic!("running");
        };
        state.activity = crate::application::pump::state::Activity::Suspended(operation);
    }
    service.set_drained(true).expect("stored");

    assert_eq!(
        service.resume(OperationKind::WaterChange),
        Err(StartError::Blocked(Blocker::SystemDrained))
    );
}
