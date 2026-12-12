#![recursion_limit = "256"]

mod common;
mod sim;

use tokio::task::LocalSet;

use aquarium_core::domain::pump::{OperationResult, OperationState, PumpId};
use aquarium_core::ports::inbound::PumpControl;

use sim::full_cycle::{drain, rig, FILL_ALL, HOURS};

#[tokio::test(start_paused = true)]
async fn without_a_hose_only_the_sump_is_emptied() {
    LocalSet::new()
        .run_until(async {
            let sim = rig().await;
            drain(&sim, 0.0).await;

            let water = sim.water();
            assert!(water.tank_l > 690.0, "{}", water.describe());
            assert!(water.drain_dry_s <= 40.0, "{}", water.describe());
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_slow_hose_still_empties_the_tank_without_running_the_pump_dry() {
    LocalSet::new()
        .run_until(async {
            let sim = rig().await;
            drain(&sim, 250.0).await;

            let water = sim.water();
            assert!(water.tank_l <= 561.0, "{}", water.describe());
            assert_eq!(water.spilled_l, 0.0, "{}", water.describe());
            assert!(water.drain_dry_s <= 300.0, "{}", water.describe());
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_full_cycle_drains_and_refills_in_batches() {
    LocalSet::new()
        .run_until(async {
            let sim = rig().await;
            let full_l = sim.water().system_l();
            drain(&sim, 1000.0).await;
            {
                let water = sim.water();
                assert!(water.tank_l <= 561.0, "{}", water.describe());
                assert_eq!(water.spilled_l, 0.0, "{}", water.describe());
            }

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
