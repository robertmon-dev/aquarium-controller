#![recursion_limit = "256"]

mod common;
mod sim;

use std::time::Duration;

use tokio::task::LocalSet;

use aquarium_core::domain::pump::{
    Blocker, OperationResult, OperationState, PumpId, PumpSettingsPatch, WaterChangePlan,
};
use aquarium_core::domain::water::WaterLevelRole;
use aquarium_core::ports::inbound::{PumpControl, StartError};

use sim::{Aquarium, Event, Fault, FloatRig, Layout, Options, Sensors, Sim, FIRMWARE_FILTER};

const LONG: Duration = Duration::from_secs(1800);
const PLAN: WaterChangePlan = WaterChangePlan {
    drain_s: 60,
    settle_s: 30,
    refill_s: 600,
};

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

async fn rig(hardware_cut: bool, reservoir_l: f64) -> Sim {
    let mut water = Aquarium::new(Layout::REAL.with_reservoir(reservoir_l));
    water.floats = Some(FloatRig {
        hardware_cut,
        ..FloatRig::WIRED
    });
    let sim = Sim::start_on(
        water,
        Options {
            sensors: Sensors::Filtered(FIRMWARE_FILTER),
            ..Options::DEFAULT
        },
    )
    .await;
    let patch: PumpSettingsPatch =
        serde_json::from_str(r#"{"refill_stop_sensor":"sump_return_level"}"#).expect("json");
    sim.service.apply_settings(patch).expect("settings");
    sim.run_for(secs(5)).await;
    sim
}

#[tokio::test(start_paused = true)]
async fn a_pump_sensor_stuck_wet_never_runs_the_return_dry() {
    LocalSet::new()
        .run_until(async {
            for hardware_cut in [false, true] {
                let sim = rig(hardware_cut, 100.0).await;
                sim.water().faults[WaterLevelRole::SumpPump.index()] = Some(Fault::StuckWet);
                sim.water().evaporate(34.0);
                let from = sim.water().t_s;
                sim.run_for(secs(300)).await;

                let water = sim.water();
                assert!(water.return_dry_s <= 2.0, "{}", water.describe());
                let switched_off = water.count_after(Event::Pump(PumpId::Return, false), from);
                assert!(switched_off >= 2, "{}", water.describe());
                let starts: Vec<f64> = water
                    .runs(PumpId::Return, from)
                    .iter()
                    .map(|run| run.0)
                    .collect();
                assert!(
                    starts.windows(2).all(|pair| pair[1] - pair[0] >= 29.8),
                    "{starts:?}"
                );
            }
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_reserve_sensor_stuck_wet_does_not_run_the_makeup_dry() {
    LocalSet::new()
        .run_until(async {
            let sim = rig(false, 8.0).await;
            sim.water().faults[WaterLevelRole::SumpReserve.index()] = Some(Fault::StuckWet);
            sim.water().evaporate(10.0);
            sim.run_for(secs(3)).await;
            sim.service.start_top_off(600).expect("top-off");
            sim.run_until(LONG, "the top-off to end", |status, _| {
                status.operation.state == OperationState::Idle
            })
            .await;

            let record = sim.service.status().last_top_off.expect("record");
            assert_eq!(record.result, OperationResult::ReservoirEmpty);
            let water = sim.water();
            assert!(water.reservoir_l < 1.5, "{}", water.describe());
            assert!(water.makeup_dry_s <= 2.0, "{}", water.describe());
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_stop_sensor_stuck_dry_does_not_overflow_the_sump() {
    LocalSet::new()
        .run_until(async {
            let sim = rig(false, 150.0).await;
            for role in [
                WaterLevelRole::SumpReturnLevel,
                WaterLevelRole::SumpMechanical,
                WaterLevelRole::SumpBiological,
            ] {
                sim.water().faults[role.index()] = Some(Fault::StuckDry);
            }
            sim.water().evaporate(5.0);
            sim.run_for(secs(3)).await;
            sim.service.start_top_off(600).expect("top-off");
            sim.run_until(LONG, "the top-off to end", |status, _| {
                status.operation.state == OperationState::Idle
            })
            .await;

            let record = sim.service.status().last_top_off.expect("record");
            assert_eq!(record.result, OperationResult::Overflow);
            let water = sim.water();
            assert!(water.return_level_cm() >= 35.5, "{}", water.describe());
            assert_eq!(water.spilled_l, 0.0);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_dead_float_expander_refuses_only_the_water_change() {
    LocalSet::new()
        .run_until(async {
            let sim = rig(true, 100.0).await;
            sim.water().floats.as_mut().expect("fitted").dead = true;
            sim.run_for(secs(3)).await;
            assert_eq!(
                sim.service.start_water_change(PLAN),
                Err(StartError::Blocked(Blocker::FloatsUnavailable))
            );
            assert!(sim.service.status().channels.return_pump.on);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_lost_float_supply_reads_as_every_load_cut() {
    LocalSet::new()
        .run_until(async {
            let sim = rig(true, 100.0).await;
            sim.water().floats.as_mut().expect("fitted").power_lost = true;
            sim.run_for(secs(3)).await;
            assert_eq!(
                sim.service.status().channels.return_pump.blocked_by,
                Some(Blocker::FloatSumpMin)
            );
            sim.water().floats.as_mut().expect("fitted").power_lost = false;
            sim.run_for(secs(35)).await;
            assert!(sim.service.status().channels.return_pump.on);
        })
        .await;
}
