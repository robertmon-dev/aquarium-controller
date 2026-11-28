use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::application::co2::{Co2Observation, Co2Service};
use crate::domain::co2::{Co2Conditions, Co2Settings, LocalTime};

pub(super) type TestService = Co2Service<VolatileCo2Store>;

const FRESH_FOR: Duration = Duration::from_secs(10);

pub(super) const NOON_IN_JUNE: LocalTime = LocalTime {
    minute: 720,
    month: 6,
};

pub(super) const NIGHT_IN_JUNE: LocalTime = LocalTime {
    minute: 100,
    month: 6,
};

pub(super) const HEALTHY: Co2Conditions = Co2Conditions {
    ph: Some(6.8),
    pumps_supervised: true,
    return_on: true,
    drain_on: false,
    makeup_on: false,
    operation_active: false,
    tank_overflow: false,
    circulation_starved: false,
    leak: false,
    flood_known: true,
    snapshot_fresh: true,
};

pub(super) fn with_ph(ph: Option<f32>) -> Co2Conditions {
    Co2Conditions { ph, ..HEALTHY }
}

pub(super) fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

pub(super) fn service_on(store: &VolatileCo2Store) -> Arc<TestService> {
    Arc::new(Co2Service::new(Co2Settings::DEFAULT, store.clone()))
}

impl TestService {
    pub(super) fn observe_fresh(
        &self,
        conditions: Co2Conditions,
        now: Instant,
        epoch_s: Option<u64>,
    ) {
        let valid_until = Some(now + FRESH_FOR);
        let observation = Co2Observation {
            conditions,
            snapshot_valid_until: valid_until,
            ph_valid_until: valid_until,
        };

        self.observe(observation, now, epoch_s);
    }
}
