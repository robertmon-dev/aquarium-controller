#![recursion_limit = "256"]

mod common;
mod sim;

use tokio::task::LocalSet;

use aquarium_core::domain::flood::FloodProbes;
use aquarium_core::domain::pump::{
    Blocker, OperationResult, OperationState, Phase, PumpId, PumpsStatus,
};
use aquarium_core::domain::water::WaterLevelRole;
use aquarium_core::ports::inbound::{PumpControl, StartError};
use aquarium_core::ports::outbound::PumpRecord;

use sim::full_cycle::{drain, rig, secs, DRAIN_ALL, FILL_ALL, HOURS};
use sim::{Aquarium, Event, Fault, Sim};

const HOSE: f64 = 1000.0;

async fn post(sim: &Sim, path: &str, json: &str) {
    let (code, response) = sim.send("POST", path, json).await;
    assert_eq!(code, 202, "{response}");
}

fn guard(status: &PumpsStatus, water: &Aquarium) {
    if !status.system_drained {
        return;
    }
    assert!(!water.pump_on(PumpId::Uv), "{}", water.describe());
    if status.operation.phase != Some(Phase::BatchPumping) {
        assert!(!water.pump_on(PumpId::Return), "{}", water.describe());
        assert!(!water.pump_on(PumpId::Makeup), "{}", water.describe());
    }
}

async fn until_phase(sim: &Sim, phase: Phase) {
    sim.run_until(HOURS, "the phase", |status, water| {
        guard(status, water);
        status.operation.phase == Some(phase)
    })
    .await;
}

async fn until_idle(sim: &Sim) -> PumpsStatus {
    sim.run_until(HOURS, "the operation to end", |status, water| {
        guard(status, water);
        status.operation.state == OperationState::Idle
    })
    .await;
    sim.service.status()
}

fn fill_result(status: &PumpsStatus) -> Option<OperationResult> {
    status.last_full_fill.map(|record| record.result)
}

fn drain_result(status: &PumpsStatus) -> Option<OperationResult> {
    status.last_full_drain.map(|record| record.result)
}

async fn assert_stays_off(sim: &Sim) {
    let from = sim.water().t_s;
    sim.run_for(secs(600)).await;
    let water = sim.water();
    for id in PumpId::ALL {
        assert_eq!(
            water.count_after(Event::Pump(id, true), from),
            0,
            "{id:?} switched on: {}",
            water.describe()
        );
    }
}

async fn assert_aborted_fill(sim: &Sim) -> PumpsStatus {
    let status = until_idle(sim).await;
    assert!(status.system_drained, "{:?}", status.last_full_fill);
    assert_stays_off(sim).await;
    status
}

macro_rules! scenario {
    ($name:ident, $sim:ident, $body:block) => {
        #[tokio::test(start_paused = true)]
        async fn $name() {
            LocalSet::new()
                .run_until(async {
                    #[allow(unused_mut)]
                    let mut $sim = rig().await;
                    $body
                })
                .await;
        }
    };
}

scenario!(
    heaters_and_co2_stay_blocked_from_drain_start_to_fill_end,
    sim,
    {
        let feed = sim.service.drained_feed();
        assert!(!feed.get());
        sim.water().hose_lph = HOSE;
        post(&sim, "/api/full-drain", DRAIN_ALL).await;
        assert!(feed.get());
        sim.run_until(HOURS, "the drain to end", |status, _| {
            assert!(feed.get());
            status.operation.state == OperationState::Idle
        })
        .await;
        sim.water().hose_lph = 0.0;
        post(&sim, "/api/full-fill", FILL_ALL).await;
        let watched = feed.clone();
        sim.run_until(HOURS, "the fill to end", move |status, _| {
            assert_eq!(watched.get(), status.system_drained);
            status.operation.state == OperationState::Idle
        })
        .await;
        assert!(!feed.get());
    }
);

scenario!(ordinary_operations_are_refused_while_drained, sim, {
    drain(&sim, HOSE).await;
    assert_eq!(
        sim.service.start_top_off(60),
        Err(StartError::Blocked(Blocker::SystemDrained))
    );
    let (code, response) = sim
        .send(
            "POST",
            "/api/water-change",
            r#"{"drain_s":30,"refill_s":30}"#,
        )
        .await;
    assert_eq!(code, 423, "{response}");
});

scenario!(a_reboot_mid_drain_stays_drained_and_finishes, sim, {
    sim.water().hose_lph = HOSE;
    post(&sim, "/api/full-drain", DRAIN_ALL).await;
    sim.run_for(secs(60)).await;
    sim.power_cut(secs(30), true).await;
    assert!(sim.service.drained_feed().get());
    let status = until_idle(&sim).await;
    assert_eq!(drain_result(&status), Some(OperationResult::Emptied));
    assert!(status.system_drained);
});

scenario!(a_reboot_mid_batch_keeps_the_batch_counter, sim, {
    drain(&sim, HOSE).await;
    post(&sim, "/api/full-fill", FILL_ALL).await;
    sim.run_until(HOURS, "the second batch", |status, water| {
        guard(status, water);
        status.operation.batch == Some(2) && status.operation.phase == Some(Phase::BatchPumping)
    })
    .await;
    sim.run_for(secs(20)).await;
    sim.power_cut(secs(30), true).await;
    sim.run_for(secs(10)).await;
    assert!(sim.service.status().operation.batch >= Some(2));
    let status = until_idle(&sim).await;
    assert!(!status.system_drained, "{:?}", status.last_full_fill);
});

scenario!(
    a_reboot_while_the_barrel_fills_resumes_and_completes,
    sim,
    {
        drain(&sim, HOSE).await;
        post(&sim, "/api/full-fill", FILL_ALL).await;
        until_phase(&sim, Phase::BarrelFilling).await;
        sim.run_for(secs(60)).await;
        sim.power_cut(secs(30), true).await;
        let status = until_idle(&sim).await;
        assert!(!status.system_drained, "{:?}", status.last_full_fill);
        assert_eq!(sim.water().spilled_l, 0.0);
    }
);

scenario!(
    an_unreadable_drained_record_at_boot_counts_as_drained,
    sim,
    {
        sim.crash(true);
        sim.store.seed(PumpRecord::Drained, b"garbage");
        sim.boot_up(true).await;
        sim.run_for(secs(60)).await;
        assert!(sim.service.status().system_drained);
        assert!(!sim.water().pump_on(PumpId::Return));
    }
);

scenario!(
    a_drained_flag_that_cannot_be_stored_keeps_the_drain_pump_off,
    sim,
    {
        sim.store
            .refuse(Some(|record, _| record == PumpRecord::Drained));
        let (code, response) = sim.send("POST", "/api/full-drain", DRAIN_ALL).await;
        assert_eq!(code, 503, "{response}");
        sim.run_for(secs(60)).await;
        assert_eq!(sim.water().drained_l, 0.0);
    }
);

scenario!(a_cancelled_drain_stays_drained, sim, {
    post(&sim, "/api/full-drain", DRAIN_ALL).await;
    sim.run_for(secs(30)).await;
    let (code, response) = sim.send("DELETE", "/api/full-drain", "").await;
    assert_eq!(code, 204, "{response}");
    assert!(sim.service.status().system_drained);
    assert_stays_off(&sim).await;
});

scenario!(a_cancelled_fill_stays_drained, sim, {
    drain(&sim, HOSE).await;
    post(&sim, "/api/full-fill", FILL_ALL).await;
    sim.run_for(secs(60)).await;
    let (code, response) = sim.send("DELETE", "/api/full-fill", "").await;
    assert_eq!(code, 204, "{response}");
    assert!(sim.service.status().system_drained);
    assert_stays_off(&sim).await;
});

scenario!(
    clearing_the_state_after_a_manual_refill_allows_normal_running,
    sim,
    {
        post(&sim, "/api/full-drain", DRAIN_ALL).await;
        let (code, _) = sim.send("DELETE", "/api/full-drain", "").await;
        assert_eq!(code, 204);
        let (code, response) = sim.send("DELETE", "/api/full-drain/state", "").await;
        assert_eq!(code, 204, "{response}");
        sim.run_for(secs(120)).await;
        assert!(!sim.service.drained_feed().get());
        assert!(sim.water().pump_on(PumpId::Return));
    }
);

scenario!(a_flood_during_the_drain_stops_the_pumps, sim, {
    post(&sim, "/api/full-drain", DRAIN_ALL).await;
    sim.run_for(secs(30)).await;
    sim.service.observe_flood(FloodProbes {
        reservoir: false,
        sump: true,
    });
    sim.run_for(secs(5)).await;
    let status = sim.service.status();
    assert_eq!(status.operation.state, OperationState::Idle);
    assert!(status.system_drained);
    assert_stays_off(&sim).await;
});

scenario!(
    a_flood_during_the_fill_stops_the_pumps_and_the_inlets,
    sim,
    {
        drain(&sim, HOSE).await;
        post(&sim, "/api/full-fill", FILL_ALL).await;
        until_phase(&sim, Phase::BarrelFilling).await;
        sim.run_for(secs(30)).await;
        sim.service.observe_flood(FloodProbes {
            reservoir: true,
            sump: false,
        });
        sim.run_for(secs(5)).await;
        assert!(!sim.water().inlet_open(), "{}", sim.water().describe());
        assert!(sim.service.status().system_drained);
        assert_stays_off(&sim).await;
    }
);

scenario!(a_dead_drain_pump_ends_drain_timeout, sim, {
    sim.water().dead[PumpId::Drain.index()] = true;
    post(&sim, "/api/full-drain", DRAIN_ALL).await;
    let status = until_idle(&sim).await;
    assert_eq!(drain_result(&status), Some(OperationResult::DrainTimeout));
    assert!(status.system_drained);
});

scenario!(
    a_sump_sensor_stuck_wet_never_ends_the_drain_as_emptied,
    sim,
    {
        sim.water().faults[WaterLevelRole::SumpPump.index()] = Some(Fault::StuckWet);
        post(&sim, "/api/full-drain", DRAIN_ALL).await;
        let status = until_idle(&sim).await;
        assert_eq!(drain_result(&status), Some(OperationResult::DrainTimeout));
        assert!(status.system_drained);
    }
);

scenario!(levels_lost_during_the_drain_abort_it, sim, {
    post(&sim, "/api/full-drain", DRAIN_ALL).await;
    sim.run_for(secs(20)).await;
    sim.water().outage = true;
    sim.run_for(secs(60)).await;
    let status = sim.service.status();
    assert_eq!(drain_result(&status), Some(OperationResult::Aborted));
    assert!(status.system_drained);
    assert!(!sim.water().pump_on(PumpId::Drain));
});

scenario!(levels_lost_during_the_fill_stop_the_makeup_pump, sim, {
    drain(&sim, HOSE).await;
    post(&sim, "/api/full-fill", FILL_ALL).await;
    sim.run_for(secs(60)).await;
    sim.water().outage = true;
    sim.run_for(secs(10)).await;
    assert!(!sim.water().pump_on(PumpId::Makeup));
    let status = assert_aborted_fill(&sim).await;
    assert_eq!(fill_result(&status), Some(OperationResult::Aborted));
});

scenario!(a_dead_makeup_pump_ends_refill_timeout, sim, {
    drain(&sim, HOSE).await;
    sim.water().dead[PumpId::Makeup.index()] = true;
    post(&sim, "/api/full-fill", FILL_ALL).await;
    let status = assert_aborted_fill(&sim).await;
    assert_eq!(fill_result(&status), Some(OperationResult::RefillTimeout));
});

scenario!(
    a_barrel_that_never_reaches_its_tds_leaves_the_system_drained,
    sim,
    {
        drain(&sim, HOSE).await;
        post(&sim, "/api/full-fill", FILL_ALL).await;
        until_phase(&sim, Phase::BarrelFilling).await;
        if let Some(barrel) = &mut sim.water().barrel {
            barrel.probe_ppm = Some(400.0);
        }
        let status = assert_aborted_fill(&sim).await;
        assert_ne!(fill_result(&status), Some(OperationResult::Completed));
    }
);

scenario!(a_lost_tds_probe_aborts_the_fill, sim, {
    drain(&sim, HOSE).await;
    post(&sim, "/api/full-fill", FILL_ALL).await;
    until_phase(&sim, Phase::BarrelFilling).await;
    if let Some(barrel) = &mut sim.water().barrel {
        barrel.probe_ppm = None;
    }
    let status = assert_aborted_fill(&sim).await;
    assert_eq!(fill_result(&status), Some(OperationResult::Aborted));
    assert!(!sim.water().inlet_open());
});

scenario!(
    a_refill_stop_sensor_stuck_wet_never_finishes_the_fill_dry,
    sim,
    {
        drain(&sim, HOSE).await;
        sim.water().faults[WaterLevelRole::SumpReturnLevel.index()] = Some(Fault::StuckWet);
        sim.run_for(secs(10)).await;
        let (code, _) = sim.send("POST", "/api/full-fill", FILL_ALL).await;
        if code == 202 {
            assert_aborted_fill(&sim).await;
        }
        assert!(sim.service.status().system_drained);
        assert_eq!(sim.water().added_l, 0.0);
    }
);

scenario!(a_refill_stop_sensor_stuck_dry_never_floods_the_sump, sim, {
    drain(&sim, HOSE).await;
    sim.water().faults[WaterLevelRole::SumpReturnLevel.index()] = Some(Fault::StuckDry);
    post(&sim, "/api/full-fill", FILL_ALL).await;
    let status = until_idle(&sim).await;
    let water = sim.water();
    assert_eq!(
        water.spilled_l,
        0.0,
        "{:?} {}",
        status.last_full_fill,
        water.describe()
    );
    assert_eq!(water.tank_spilled_l, 0.0, "{}", water.describe());
});

scenario!(a_dead_return_pump_never_ends_the_fill_as_done, sim, {
    drain(&sim, HOSE).await;
    sim.water().dead[PumpId::Return.index()] = true;
    post(&sim, "/api/full-fill", FILL_ALL).await;
    let status = assert_aborted_fill(&sim).await;
    assert_eq!(fill_result(&status), Some(OperationResult::Incomplete));
});
