#![recursion_limit = "256"]

mod common;
mod sim;

use std::time::Duration;

use tokio::task::LocalSet;

use aquarium_core::domain::pump::{OperationResult, OperationState, PumpId, PumpSettingsPatch};
use aquarium_core::ports::inbound::PumpControl;

use sim::{Aquarium, BarrelRig, Layout, Options, Sensors, Sim, FIRMWARE_FILTER};

pub const HOURS: Duration = Duration::from_secs(8 * 3600);
pub const DRAIN_ALL: &str = r#"{"confirm":"drain_all"}"#;
pub const FILL_ALL: &str = r#"{"confirm":"fill_all"}"#;

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn layout() -> Layout {
    Layout {
        reserve_wet_l: 10.0,
        reservoir_ready_l: 100.0,
        reservoir_full_l: 110.0,
        ..Layout::REAL.with_reservoir(110.0)
    }
}

async fn rig() -> Sim {
    let mut water = Aquarium::new(layout());
    water.barrel = Some(BarrelRig::PLUMBED);
    let sim = Sim::start_on(
        water,
        Options {
            sensors: Sensors::Filtered(FIRMWARE_FILTER),
            ..Options::DEFAULT
        },
    )
    .await;
    let patch: PumpSettingsPatch = serde_json::from_str(
        r#"{"refill_stop_sensor":"sump_return_level","system_volume_l":900,"reservoir_ready_l":100,"flow_lph":{"makeup":600,"drain":1500}}"#,
    )
    .expect("json");
    sim.service.apply_settings(patch).expect("settings");
    sim.run_for(secs(10)).await;
    sim
}

async fn empty_by_hand(sim: &Sim) {
    let (code, response) = sim.send("POST", "/api/full-drain", DRAIN_ALL).await;
    assert_eq!(code, 202, "{response}");
    let (code, response) = sim.send("DELETE", "/api/full-drain", "").await;
    assert_eq!(code, 204, "{response}");
    {
        let mut water = sim.water();
        water.tank_l = water.layout.drain_intake_l;
        for litres in &mut water.sump {
            *litres *= 0.3;
        }
    }
    sim.run_for(secs(60)).await;
}

#[tokio::test(start_paused = true)]
async fn a_full_fill_brings_an_empty_system_back_in_batches() {
    LocalSet::new()
        .run_until(async {
            let sim = rig().await;
            let full_l = sim.water().system_l();
            empty_by_hand(&sim).await;

            let (code, response) = sim.send("POST", "/api/full-fill", FILL_ALL).await;
            assert_eq!(code, 202, "{response}");
            let mut batches = 0;
            sim.run_until(HOURS, "the fill to end", |status, water| {
                batches = batches.max(status.operation.batch.unwrap_or(0));
                assert!(
                    !(water.inlet_open() && water.flowing(PumpId::Makeup)),
                    "the barrel is filled while it is pumped out: {}",
                    water.describe()
                );
                status.operation.state == OperationState::Idle
            })
            .await;

            let filled = sim.service.status();
            let water = sim.water();
            assert!(
                matches!(
                    filled.last_full_fill.map(|record| record.result),
                    Some(OperationResult::SumpFull | OperationResult::Overflow)
                ),
                "batches {batches} {:?} {}",
                filled.last_full_fill,
                water.describe()
            );
            assert!(!filled.system_drained);
            assert!(batches >= 2, "batches {batches}");
            assert!(water.system_l() > full_l - 40.0, "{}", water.describe());
            assert_eq!(water.spilled_l, 0.0);
            assert_eq!(water.tank_spilled_l, 0.0);
            assert!(water.return_dry_s <= 10.0, "{}", water.describe());
        })
        .await;
}
