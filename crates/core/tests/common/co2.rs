use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::net::TcpListener;
use tokio::time::Instant;

use aquarium_core::adapters::inbound::http;
use aquarium_core::adapters::outbound::memory::{
    InMemoryTelemetryStore, VolatileCalibrationStore, VolatileCo2Store,
};
use aquarium_core::application::co2::{Co2Observation, Co2Service};
use aquarium_core::application::CalibrationService;
use aquarium_core::domain::co2::{Co2Conditions, Co2Lockout, Co2Settings, Co2StatusDto, PhLatch};

use super::{
    body, calibration_defaults, config, get, heaters, lighting, parse_body, pumps, raw, reservoir,
    status_of, sump_light, TOKEN,
};

pub const CO2_REFUSED: &str = "volatile CO2 store: write failed";

pub const CO2_STATUS: &str = "/api/co2";
pub const CO2_SETTINGS: &str = "/api/co2/settings";
pub const CO2_OVERRIDE: &str = "/api/co2/override";
pub const CO2_LOCK: &str = "/api/co2/lock";
pub const CO2_PH_LATCH: &str = "/api/co2/ph-latch";

const OBSERVATION_VALID_FOR: Duration = Duration::from_secs(60);

pub type TestCo2 = Co2Service<VolatileCo2Store>;

pub fn co2_with(store: VolatileCo2Store) -> Arc<TestCo2> {
    Arc::new(Co2Service::new(Co2Settings::DEFAULT, store))
}

pub fn co2() -> Arc<TestCo2> {
    co2_with(VolatileCo2Store::default())
}

pub fn co2_store_with(lockout: Co2Lockout) -> VolatileCo2Store {
    let store = VolatileCo2Store::default();
    store.put_lockout(lockout);
    store
}

pub fn latched() -> Co2Lockout {
    Co2Lockout {
        manual_lock: false,
        ph_latch: Some(PhLatch {
            tripped_at_epoch_s: Some(1_750_000_000),
            ph: 6.2,
        }),
    }
}

pub fn ready_conditions(ph: f32) -> Co2Conditions {
    Co2Conditions {
        ph: Some(ph),
        pumps_supervised: true,
        return_on: true,
        flood_known: true,
        snapshot_fresh: true,
        system_drained: false,
        ..Co2Conditions::STALE
    }
}

pub fn observe_conditions(co2: &TestCo2, conditions: Co2Conditions) {
    let now = Instant::now();
    let valid_until = Some(now + OBSERVATION_VALID_FOR);

    co2.observe(
        Co2Observation {
            conditions,
            snapshot_valid_until: valid_until,
            ph_valid_until: valid_until,
        },
        now,
        None,
    );
}

pub fn observe_ready(co2: &TestCo2, ph: f32) {
    observe_conditions(co2, ready_conditions(ph));
}

pub async fn start_with_co2(co2: Arc<TestCo2>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    tokio::task::spawn_local(http::run(
        listener,
        Arc::new(InMemoryTelemetryStore::new()),
        lighting(),
        Arc::new(CalibrationService::new(
            calibration_defaults(),
            VolatileCalibrationStore::default(),
        )),
        heaters(),
        pumps(),
        reservoir(),
        sump_light(),
        co2,
        config(),
    ));

    addr
}

pub fn co2_ok<T: DeserializeOwned>(response: &str) -> T {
    assert_eq!(status_of(response), 200, "got: {response}");
    parse_body(response)
}

pub async fn co2_put(addr: SocketAddr, path: &str, json: &str) -> String {
    raw(addr, &body("PUT", path, Some(TOKEN), json)).await
}

pub async fn co2_patch(addr: SocketAddr, json: &str) -> String {
    raw(addr, &body("PATCH", CO2_SETTINGS, Some(TOKEN), json)).await
}

pub async fn co2_status(addr: SocketAddr) -> Co2StatusDto {
    co2_ok(&raw(addr, &get(CO2_STATUS, Some(TOKEN))).await)
}

pub async fn co2_settings(addr: SocketAddr) -> Co2Settings {
    co2_ok(&raw(addr, &get(CO2_SETTINGS, Some(TOKEN))).await)
}
