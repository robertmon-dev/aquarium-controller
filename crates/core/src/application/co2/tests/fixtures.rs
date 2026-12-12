use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::application::co2::{Co2Observation, Co2Service};
use crate::domain::co2::{Co2Conditions, Co2Settings, LocalTime};
use crate::domain::flood::FloodProbes;
use crate::domain::metrics::TankTelemetryDto;
use crate::domain::pump::Supervision;
use crate::ports::outbound::Co2Valve;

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
    system_drained: false,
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

pub(super) fn running() -> TankTelemetryDto {
    let mut snapshot = TankTelemetryDto::empty();
    snapshot.pumps.return_pump = true;
    snapshot.pumps.return_confirmed = true;
    snapshot.pumps.supervision = Supervision::Active;
    snapshot.flood.probes = Some(FloodProbes {
        reservoir: false,
        sump: false,
    });
    snapshot
}

impl TestService {
    pub(super) fn sample_ph_for(&self, ph: f32, start: Instant, seconds: u64, epoch: Option<u64>) {
        for offset in (0..seconds).step_by(5) {
            self.observe_fresh(
                with_ph(Some(ph)),
                at(start, offset),
                epoch.map(|s| s + offset),
            );
        }
    }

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

#[derive(Clone, Default)]
pub(super) struct FakeValve {
    log: Arc<Mutex<Vec<bool>>>,
    open: Arc<AtomicBool>,
    refusing_open: Arc<AtomicBool>,
    refusing_close: Arc<AtomicBool>,
}

impl FakeValve {
    pub(super) fn writes(&self) -> Vec<bool> {
        self.log.lock().unwrap().clone()
    }

    pub(super) fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    pub(super) fn refuse_open(&self, refusing: bool) {
        self.refusing_open.store(refusing, Ordering::SeqCst);
    }

    pub(super) fn refuse_close(&self, refusing: bool) {
        self.refusing_close.store(refusing, Ordering::SeqCst);
    }
}

impl Co2Valve for FakeValve {
    fn set(&mut self, open: bool) -> Result<(), &'static str> {
        self.log.lock().unwrap().push(open);

        let refusing = if open {
            &self.refusing_open
        } else {
            &self.refusing_close
        };

        if refusing.load(Ordering::SeqCst) {
            return Err("fake: the CO2 relay is stuck");
        }

        self.open.store(open, Ordering::SeqCst);
        Ok(())
    }
}
