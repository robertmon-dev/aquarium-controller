use std::time::Duration;

use aquarium_core::domain::pump::{OperationResult, OperationState, PumpId, PumpSettingsPatch};
use aquarium_core::ports::inbound::PumpControl;

use super::{Aquarium, BarrelRig, Layout, Options, Sensors, Sim, FIRMWARE_FILTER};

pub const HOURS: Duration = Duration::from_secs(48 * 3600);
pub const DRAIN_ALL: &str = r#"{"confirm":"drain_all"}"#;
pub const FILL_ALL: &str = r#"{"confirm":"fill_all"}"#;

pub fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

pub fn layout() -> Layout {
    Layout {
        reserve_wet_l: 10.0,
        reservoir_ready_l: 100.0,
        reservoir_full_l: 110.0,
        sump_suction_cm: Some(4.0),
        ..Layout::REAL.with_reservoir(110.0)
    }
}

pub async fn rig() -> Sim {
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

pub async fn drain(sim: &Sim, hose_lph: f64) {
    sim.water().hose_lph = hose_lph;
    let (code, response) = sim.send("POST", "/api/full-drain", DRAIN_ALL).await;
    assert_eq!(code, 202, "{response}");
    sim.run_until(HOURS, "the drain to end", |status, water| {
        assert!(!water.pump_on(PumpId::Return), "{}", water.describe());
        assert!(!water.pump_on(PumpId::Uv), "{}", water.describe());
        status.operation.state == OperationState::Idle
    })
    .await;
    let status = sim.service.status();
    assert_eq!(
        status.last_full_drain.map(|record| record.result),
        Some(OperationResult::Emptied),
        "{}",
        sim.water().describe()
    );
    assert!(status.system_drained);
    sim.water().hose_lph = 0.0;
}
