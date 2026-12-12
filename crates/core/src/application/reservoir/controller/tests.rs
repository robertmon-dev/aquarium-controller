use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::{PumpController, PumpService, PumpTiming};
use crate::application::reservoir::fixtures::*;
use crate::domain::pump::{PumpId, PumpSettings, WaterChangePlan};
use crate::domain::reservoir::{
    FillResult, FillTrigger, OverrideTarget, ReservoirBlocker, ReservoirChannel, ReservoirSettings,
};
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot};
use crate::ports::inbound::{PumpControl, ReservoirControl};
use crate::ports::outbound::{
    BarrelHoldSource, BarrelOffConfirmation, PumpOutputs, ReservoirRecord,
};

use ReservoirChannel::{Booster, Mixer, RoValve, TapValve};

const AUTO: ReservoirSettings = ReservoirSettings {
    auto_fill: true,
    ..RO_ONLY
};

fn auto_fill_running() -> Rig {
    let mut rig = Rig::new(AUTO);
    rig.run(601);
    assert_eq!(
        rig.status().fill.map(|fill| fill.trigger),
        Some(FillTrigger::Auto)
    );
    rig.run(5);
    assert!(rig.relays.pin(RoValve));
    rig
}

fn step(rig: &mut Rig, seconds: u64, times: u64) {
    for _ in 0..times {
        rig.now += Duration::from_secs(seconds);
        rig.clock.advance(seconds);
        rig.tick();
    }
}

fn assert_paused_not_finished(rig: &Rig) {
    let status = rig.status();
    assert!(status.fill.is_some());
    assert!(status.last.is_none());
    assert!(!status.auto_latched);
    assert!(status.fault.is_none());
}

#[test]
fn a_manual_fill_opens_the_ro_valve_and_then_the_booster() {
    let mut rig = Rig::new(RO_ONLY);
    rig.start_fill().expect("started");

    rig.run(1);
    assert!(rig.relays.pin(RoValve));
    assert!(!rig.relays.pin(Booster));

    rig.run(2);
    assert!(rig.relays.pin(Booster));
    assert!(rig.relays.pin(Mixer));
    assert!(!rig.relays.pin(TapValve));
}

#[test]
fn the_tap_valve_waits_for_a_successful_ro_off() {
    let mut rig = Rig::new(RO_ONLY);
    rig.set_override(OverrideTarget::Ro, true, Some(60))
        .expect("ro on");
    rig.run(3);
    assert!(rig.relays.pin(RoValve));

    rig.relays.refuse_off(Some(RoValve));
    rig.service.clear_override(OverrideTarget::Ro);
    rig.set_override(OverrideTarget::Tap, true, Some(60))
        .expect("tap accepted");
    rig.run(3);

    assert!(rig.relays.pin(RoValve));
    assert!(!rig.relays.pin(TapValve));
    let status = rig.status();
    assert!(status.channels.ro_valve.output_error);
    assert_eq!(
        status.channels.tap_valve.blocked_by,
        Some(ReservoirBlocker::Interlock)
    );

    rig.relays.refuse_off(None);
    rig.run(2);
    assert!(!rig.relays.pin(RoValve));
    assert!(rig.relays.pin(TapValve));
}

#[test]
fn a_booster_stuck_on_still_closes_the_ro_valve_and_ends_the_fill() {
    let mut rig = Rig::new(RO_ONLY);
    rig.start_fill().expect("started");
    rig.run(5);
    assert!(rig.relays.pin(Booster));

    rig.relays.refuse_off(Some(Booster));
    rig.hold = BarrelHold::WaterOperation;
    rig.run(2);

    assert!(!rig.relays.pin(RoValve));
    assert!(rig.relays.pin(Booster));
    assert_eq!(
        rig.status().last.map(|record| record.result),
        Some(FillResult::Blocked)
    );
}

#[test]
fn a_water_change_closes_both_inlets_and_keeps_the_mixer() {
    let mut rig = Rig::new(RO_ONLY);
    rig.start_fill().expect("started");
    rig.run(5);

    rig.hold = BarrelHold::WaterOperation;
    rig.run(3);
    assert_eq!(rig.relays.pins(), [false, false, false, true]);
    let status = rig.status();
    assert_eq!(
        status.channels.ro_valve.blocked_by,
        Some(ReservoirBlocker::WaterChange)
    );
    assert!(status.fill.is_some());

    rig.hold = BarrelHold::None;
    rig.run(4);
    assert!(rig.relays.pin(RoValve));
    assert!(rig.relays.pin(Booster));
}

#[test]
fn running_fill_is_interrupted_not_faulted_when_hold_starts() {
    let mut rig = Rig::new(RO_ONLY);
    rig.start_fill().expect("started");
    rig.run(5);
    assert_eq!(rig.relays.pins(), [true, true, false, true]);

    rig.hold = BarrelHold::FullDrain;
    rig.run(3);
    assert_eq!(rig.relays.pins(), [false; 4]);
    let status = rig.status();
    assert_eq!(
        status.channels.ro_valve.blocked_by,
        Some(ReservoirBlocker::WaterChange)
    );
    assert_eq!(
        status.channels.mixer.blocked_by,
        Some(ReservoirBlocker::FullDrain)
    );
    assert!(status.water_change_active);
    assert!(status.fill.is_some());
    assert!(status.fault.is_none());
    assert!(status.last.is_none());

    rig.hold = BarrelHold::None;
    rig.run(4);
    assert!(rig.relays.pin(RoValve));
    assert!(rig.relays.pin(Booster));
    assert!(rig.relays.pin(Mixer));
    assert!(rig.status().fault.is_none());
}

#[test]
fn a_failed_on_write_ends_the_fill_as_blocked() {
    let mut rig = Rig::new(RO_ONLY);
    rig.relays.refuse_on(Some(RoValve));
    rig.start_fill().expect("started");

    rig.run(1);
    assert!(!rig.relays.pin(RoValve));
    assert!(rig.status().channels.ro_valve.output_error);

    rig.run(1);
    assert_eq!(rig.relays.pins(), [false; 4]);
    assert_eq!(
        rig.status().last.map(|record| record.result),
        Some(FillResult::Blocked)
    );
}

#[test]
fn an_unplugged_harness_counts_as_missing_levels() {
    let mut rig = Rig::new(RO_ONLY);
    rig.levels = barrel(&[
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
        WaterLevelRole::SumpPump,
        WaterLevelRole::SumpReturnLevel,
    ]);
    rig.start_fill().expect("started");
    rig.run(5);
    assert!(rig.relays.pin(RoValve));

    rig.levels = WaterLevelSnapshot::dry();
    rig.run(1);

    assert_eq!(rig.relays.pins(), [false; 4]);
    let status = rig.status();
    assert_eq!(
        status.channels.ro_valve.blocked_by,
        Some(ReservoirBlocker::LevelsUnavailable)
    );
    assert_eq!(
        status.last.map(|record| record.result),
        Some(FillResult::Blocked)
    );
}

#[test]
fn runtime_is_stored_whenever_an_output_switches() {
    let mut rig = Rig::new(RO_ONLY);
    rig.start_fill().expect("started");
    rig.run(11);
    rig.cancel_fill().expect("cancelled");
    rig.run(1);

    let stored: [u64; 4] = rig
        .store
        .decode(ReservoirRecord::Runtime)
        .expect("runtime stored");
    assert_eq!(stored[RoValve.index()], 11);
}

#[test]
fn a_refused_on_write_before_a_start_does_not_end_the_new_fill() {
    let mut rig = Rig::new(RO_ONLY);
    rig.relays.refuse_on(Some(TapValve));
    rig.set_override(OverrideTarget::Tap, true, Some(60))
        .expect("tap on");
    rig.run(1);
    assert!(rig.status().channels.tap_valve.output_error);

    rig.relays.refuse_on(None);
    rig.start_fill().expect("started");
    rig.run(2);

    assert!(rig.status().fill.is_some());
    assert!(rig.relays.pin(RoValve));
}

#[test]
fn a_hold_longer_than_the_fill_limit_does_not_time_the_fill_out() {
    let mut rig = auto_fill_running();

    rig.hold = BarrelHold::WaterOperation;
    step(&mut rig, 600, 3 * u64::from(AUTO.max_duration_s) / 600);
    assert_eq!(rig.relays.pins(), [false, false, false, true]);
    assert_paused_not_finished(&rig);

    rig.hold = BarrelHold::None;
    rig.run(4);
    assert!(rig.relays.pin(RoValve));
    assert!(rig.relays.pin(Booster));
    assert_paused_not_finished(&rig);

    rig.levels = barrel(&FULL);
    rig.run(3);
    let status = rig.status();
    assert_eq!(
        status.last.map(|record| record.result),
        Some(FillResult::Completed)
    );
    assert!(!status.auto_latched);
}

#[test]
fn a_barrel_drawn_empty_during_a_hold_does_not_block_the_fill() {
    let mut rig = auto_fill_running();

    rig.hold = BarrelHold::FullDrain;
    rig.levels = barrel(&[]);
    step(&mut rig, 60, 60);
    assert_eq!(rig.relays.pins(), [false; 4]);
    assert_paused_not_finished(&rig);

    rig.hold = BarrelHold::None;
    rig.run(3);
    assert!(rig.relays.pin(RoValve));
    rig.levels = barrel(&HALF);
    rig.run(30);
    assert!(rig.relays.pin(RoValve));
    assert_paused_not_finished(&rig);
}

#[test]
fn barrel_outputs_are_confirmed_off_only_after_a_successful_off() {
    let mut rig = Rig::new(RO_ONLY);
    assert!(rig.service.inlets_confirmed_off());
    assert!(rig.service.mixer_confirmed_off());

    rig.start_fill().expect("started");
    rig.run(5);
    assert!(!rig.service.inlets_confirmed_off());
    assert!(!rig.service.mixer_confirmed_off());

    rig.hold = BarrelHold::WaterOperation;
    rig.run(1);
    assert!(rig.service.inlets_confirmed_off());
    assert!(!rig.service.mixer_confirmed_off());

    rig.hold = BarrelHold::FullDrain;
    rig.run(1);
    assert!(rig.service.mixer_confirmed_off());

    rig.hold = BarrelHold::None;
    rig.run(4);
    assert!(rig.relays.pin(RoValve));
    rig.relays.refuse_off(Some(RoValve));
    rig.hold = BarrelHold::WaterOperation;
    rig.run(2);
    assert!(rig.status().channels.ro_valve.output_error);
    assert!(!rig.service.inlets_confirmed_off());
}

#[derive(Clone, Default)]
struct PumpPins(Arc<Mutex<[bool; 4]>>);

impl PumpOutputs for PumpPins {
    fn set(&mut self, id: PumpId, on: bool) -> Result<(), &'static str> {
        self.0.lock().unwrap()[id.index()] = on;
        Ok(())
    }
}

#[test]
fn a_failed_inlet_off_keeps_the_drain_interlocked() {
    let mut rig = Rig::new(RO_ONLY);
    rig.start_fill().expect("started");
    rig.run(5);
    rig.relays.refuse_off(Some(RoValve));

    let pump = Arc::new(PumpService::new(
        PumpSettings::DEFAULT,
        Arc::new(VolatilePumpStore::default()),
        Arc::clone(&rig.clock),
        None,
    ));
    let pins = PumpPins::default();
    let mut pumps = PumpController::new(pins.clone(), Arc::clone(&pump), PumpTiming::DEFAULT)
        .with_barrel(rig.service.clone());
    let levels = barrel(&[
        WaterLevelRole::SumpPump,
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
    ]);
    pumps.tick(Some(&levels), rig.now);
    pump.start_water_change(WaterChangePlan {
        drain_s: 60,
        settle_s: 0,
        refill_s: 60,
    })
    .expect("accepted");

    for _ in 0..3 {
        rig.hold = pump.barrel_hold();
        rig.run(1);
        pumps.tick(Some(&levels), rig.now);
    }
    assert!(rig.status().channels.ro_valve.output_error);
    assert!(!pins.0.lock().unwrap()[PumpId::Drain.index()]);

    rig.relays.refuse_off(None);
    rig.run(1);
    pumps.tick(Some(&levels), rig.now);
    assert!(pins.0.lock().unwrap()[PumpId::Drain.index()]);
}
