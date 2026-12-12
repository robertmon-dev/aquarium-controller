use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::application::pump::bench::*;
use crate::application::pump::fixtures::*;
use crate::domain::pump::{
    phase_timeout_s, Blocker, ChannelFault, FlowRates, OperationKind, OperationResult,
    OperationState, PumpId, PumpSettingsPatch, Supervision, WaterChangePlan,
};
use crate::ports::inbound::PumpControl;

#[test]
fn each_water_mover_needs_a_successful_off_for_its_opposite_even_from_idle() {
    for (starting, opposite) in [
        (PumpId::Drain, PumpId::Makeup),
        (PumpId::Makeup, PumpId::Drain),
    ] {
        let mut bench = Bench::new();
        let levels = healthy();
        bench.tick(&levels);
        bench.outputs.refuse_off(Some(opposite));
        if starting == PumpId::Drain {
            bench.service.start_water_change(PLAN).unwrap();
        } else {
            bench.service.start_top_off(60).unwrap();
        }
        bench.tick(&levels);
        assert!(!bench.outputs.switched_on(starting));
        assert!(bench.outputs.failed_offs(opposite) > 0);

        bench.outputs.refuse_off(None);
        bench.run(1, &levels);
        assert!(bench.outputs.pin(starting));
    }
}

#[test]
fn regression_a_stalled_drain_releases_circulation() {
    let mut bench = Bench::new();
    let levels = healthy();
    bench.service.set_supervision(Supervision::Active);
    bench.tick(&levels);
    assert!(bench.outputs.pin(PumpId::Return));

    bench.service.start_water_change(PLAN).expect("accepted");
    bench.outputs.refuse_off(Some(PumpId::Makeup));
    bench.run(60 * 60, &levels);

    assert!(bench.outputs.failed_offs(PumpId::Makeup) > 0);
    assert!(!bench.outputs.switched_on(PumpId::Drain));
    assert!(!bench.outputs.switched_on(PumpId::Makeup));
    let status = bench.service.status();
    assert_eq!(
        status.operation.state,
        OperationState::Idle,
        "an hour elapsed without the drain ever switching on"
    );
    let record = status.last_water_change.expect("stalled drain recorded");
    assert_eq!(record.drain_ran_s, 0);
    assert!(!matches!(
        record.result,
        OperationResult::Completed | OperationResult::SumpFull | OperationResult::Overflow
    ));
    assert!(bench.outputs.pin(PumpId::Return));
    assert!(bench.outputs.pin(PumpId::Uv));
}

#[test]
fn the_drain_waits_for_a_successful_return_off() {
    let mut bench = Bench::new();
    let levels = healthy();
    bench.service.set_supervision(Supervision::Active);
    bench.tick(&levels);
    assert!(bench.outputs.pin(PumpId::Return));

    bench.outputs.refuse_off(Some(PumpId::Return));
    bench.service.start_water_change(PLAN).expect("accepted");
    bench.run(5, &levels);

    assert!(!bench.outputs.switched_on(PumpId::Drain));
    let status = bench.service.status();
    assert_eq!(status.channels.drain.blocked_by, Some(Blocker::Interlock));

    bench.outputs.refuse_off(None);
    bench.run(2, &levels);
    assert!(!bench.outputs.pin(PumpId::Return));
    assert!(bench.outputs.switched_on(PumpId::Drain));
}

#[test]
fn a_drain_that_fails_to_switch_off_blocks_makeup_and_circulation_until_it_stops() {
    let mut bench = Bench::new();
    let healthy = healthy();
    bench.tick(&healthy);
    bench
        .service
        .start_water_change(WaterChangePlan {
            drain_s: 1,
            settle_s: 30,
            refill_s: 4,
        })
        .expect("idle");
    bench.tick(&healthy);
    assert!(bench.outputs.pin(PumpId::Drain));

    bench.outputs.refuse_off(Some(PumpId::Drain));
    bench.run(32, &healthy);

    let status = bench.service.status();
    assert_eq!(status.operation.state, OperationState::Settling);
    assert_eq!(status.channels.drain.fault, Some(ChannelFault::OutputError));
    assert!(status.channels.drain.on, "the drain may still be running");
    assert_eq!(status.operation.settle_ran_s, 0);
    assert_eq!(status.operation.drain_ran_s, 32);
    assert_eq!(
        status.channels.return_pump.blocked_by,
        Some(Blocker::WaterChange)
    );
    assert_eq!(status.channels.uv.blocked_by, Some(Blocker::ReturnOff));
    assert!(bench.outputs.pin(PumpId::Drain));
    assert!(!bench.outputs.pin(PumpId::Return));
    assert!(!bench.outputs.pin(PumpId::Uv));
    assert!(!bench.outputs.pin(PumpId::Makeup));
    assert!(!bench.outputs.switched_on(PumpId::Makeup));
    assert!(bench.outputs.failed_offs(PumpId::Drain) >= 4);

    bench.outputs.refuse_off(None);
    bench.run(1, &healthy);
    assert!(!bench.outputs.pin(PumpId::Drain));
    bench.run(29, &healthy);
    assert!(!bench.outputs.pin(PumpId::Makeup));
    assert!(!bench.outputs.pin(PumpId::Return));
    bench.run(1, &healthy);
    assert!(bench.outputs.pin(PumpId::Makeup));
    assert!(bench.outputs.pin(PumpId::Return));
    assert!(bench.outputs.pin(PumpId::Uv));
    assert_eq!(bench.service.status().channels.drain.fault, None);
}

#[test]
fn a_drain_that_cannot_switch_off_times_out_even_with_zero_settling_time() {
    let mut bench = Bench::new();
    let levels = healthy();
    let plan = WaterChangePlan {
        settle_s: 0,
        ..PLAN
    };
    bench.tick(&levels);
    bench.service.start_water_change(plan).unwrap();
    bench.tick(&levels);
    bench.outputs.refuse_off(Some(PumpId::Drain));
    bench.run(u64::from(phase_timeout_s(plan.drain_s)) + 1, &levels);

    let status = bench.service.status();
    let record = status.last_water_change.unwrap();
    assert_eq!(record.result, OperationResult::DrainTimeout);
    assert_eq!(record.settle_ran_s, 0);
    assert_eq!(record.refill_ran_s, 0);
    assert_eq!(
        status.channels.return_pump.blocked_by,
        Some(Blocker::Interlock)
    );
    assert!(!bench.outputs.switched_on(PumpId::Makeup));
}

#[test]
fn a_water_change_does_not_drain_while_the_top_off_makeup_may_still_run() {
    let mut bench = Bench::new();
    let healthy = healthy();
    bench.tick(&healthy);
    bench.service.start_top_off(60).expect("idle");
    bench.run(1, &healthy);
    assert!(bench.outputs.pin(PumpId::Makeup));

    bench.outputs.refuse_off(Some(PumpId::Makeup));
    bench.service.start_water_change(PLAN).expect("preempts");
    bench.run(3, &healthy);

    let status = bench.service.status();
    assert_eq!(status.operation.state, OperationState::Draining);
    assert_eq!(status.operation.drain_ran_s, 0);
    assert_eq!(
        status.channels.makeup.fault,
        Some(ChannelFault::OutputError)
    );
    assert_eq!(status.channels.drain.blocked_by, Some(Blocker::Interlock));
    assert!(bench.outputs.pin(PumpId::Makeup));
    assert!(!bench.outputs.pin(PumpId::Drain));
    assert!(!bench.outputs.switched_on(PumpId::Drain));
}

#[test]
fn regression_losing_supervision_while_settling_keeps_makeup_off() {
    let mut bench = Bench::new();
    let levels = healthy();
    bench.service.set_supervision(Supervision::Active);
    bench.tick(&levels);
    bench.service.start_water_change(PLAN).expect("accepted");
    bench.tick(&levels);
    bench.run(u64::from(PLAN.drain_s), &levels);
    assert_eq!(
        bench.service.status().operation.state,
        OperationState::Settling
    );
    assert!(!bench.outputs.switched_on(PumpId::Makeup));

    bench.service.set_supervision(Supervision::Unavailable);
    bench.run(u64::from(PLAN.settle_s + PLAN.refill_s), &levels);

    assert!(
        !bench.outputs.switched_on(PumpId::Makeup),
        "makeup switched on after watchdog supervision was lost"
    );
}

#[test]
fn top_off_and_water_change_refused_while_drained() {
    use crate::ports::inbound::StartError;

    let mut bench = Bench::new();
    let levels = healthy();
    bench.tick(&levels);
    bench.service.set_drained(true).expect("stored");
    bench.tick(&levels);

    assert!(matches!(
        bench.service.start_top_off(60),
        Err(StartError::Blocked(Blocker::SystemDrained))
    ));
    assert!(matches!(
        bench.service.start_water_change(PLAN),
        Err(StartError::Blocked(Blocker::SystemDrained))
    ));
    assert!(!bench.outputs.pin(PumpId::Return));
    assert!(!bench.outputs.pin(PumpId::Uv));
}

#[test]
fn operation_start_waits_for_inlets_off_confirmation() {
    let barrel = Arc::new(FakeBarrel::default());
    let mut bench = Bench::new().with_barrel(Arc::clone(&barrel));
    let levels = healthy();
    bench.tick(&levels);

    barrel.inlets_on.store(true, Ordering::Relaxed);
    bench.service.start_water_change(PLAN).expect("accepted");
    bench.run(3, &levels);
    assert!(!bench.outputs.switched_on(PumpId::Drain));
    assert_eq!(
        bench.service.status().channels.drain.blocked_by,
        Some(Blocker::Interlock)
    );

    barrel.inlets_on.store(false, Ordering::Relaxed);
    bench.run(1, &levels);
    assert!(bench.outputs.pin(PumpId::Drain));
    bench
        .service
        .cancel(OperationKind::WaterChange)
        .expect("cancelled");
    bench.run(1, &levels);

    barrel.inlets_on.store(true, Ordering::Relaxed);
    bench.service.start_top_off(60).expect("accepted");
    bench.run(3, &levels);
    assert!(!bench.outputs.pin(PumpId::Makeup));
    barrel.inlets_on.store(false, Ordering::Relaxed);
    bench.run(1, &levels);
    assert!(bench.outputs.pin(PumpId::Makeup));
}

#[test]
fn a_full_drain_also_waits_for_the_mixer_off() {
    let barrel = Arc::new(FakeBarrel::default());
    let mut bench = Bench::new().with_barrel(Arc::clone(&barrel));
    bench
        .service
        .apply_settings(PumpSettingsPatch {
            system_volume_l: Some(Some(100)),
            flow_lph: Some(FlowRates {
                makeup: Some(600),
                drain: Some(3600),
            }),
            ..PumpSettingsPatch::default()
        })
        .expect("valid");
    let levels = healthy();
    bench.tick(&levels);

    barrel.mixer_on.store(true, Ordering::Relaxed);
    bench.service.start_full_drain().expect("accepted");
    bench.run(3, &levels);
    assert!(!bench.outputs.switched_on(PumpId::Drain));

    barrel.mixer_on.store(false, Ordering::Relaxed);
    bench.run(1, &levels);
    assert!(bench.outputs.pin(PumpId::Drain));
}

#[test]
fn a_running_mixer_does_not_delay_a_water_change() {
    let barrel = Arc::new(FakeBarrel::default());
    let mut bench = Bench::new().with_barrel(Arc::clone(&barrel));
    let levels = healthy();
    bench.tick(&levels);

    barrel.mixer_on.store(true, Ordering::Relaxed);
    bench.service.start_water_change(PLAN).expect("accepted");
    bench.run(1, &levels);
    assert!(bench.outputs.pin(PumpId::Drain));
}
