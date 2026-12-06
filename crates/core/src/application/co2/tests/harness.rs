use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{watch, Notify};
use tokio::time::Instant;

use super::fixtures::{running, service_on, FakeValve, TestService, NOON_IN_JUNE};
use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::application::co2::{co2_loop, Co2Controller, Co2Timing};
use crate::application::supervision::BeatProbe;
use crate::domain::co2::LocalTime;
use crate::domain::cron::CivilTime;
use crate::domain::metrics::TankTelemetryDto;
use crate::domain::supervision::LoopName;
use crate::ports::outbound::{Clock, PhSample};

pub(super) const TIMING: Co2Timing = Co2Timing {
    stale_check: Duration::from_secs(1),
    snapshot_stale: Duration::from_secs(10),
    ph_stale: Duration::from_secs(10),
};

pub(super) const EPOCH: u64 = 1_800_000_000;

pub(super) struct FixedClock(pub(super) LocalTime);

impl Clock for FixedClock {
    fn epoch_seconds(&self) -> Option<u64> {
        Some(EPOCH)
    }

    fn uptime_seconds(&self) -> u64 {
        0
    }

    fn local_minute_of_day(&self) -> Option<u16> {
        Some(self.0.minute)
    }

    fn local_month(&self) -> Option<u8> {
        Some(self.0.month)
    }

    fn local_civil_time(&self) -> Option<CivilTime> {
        None
    }
}

pub(super) struct Loop {
    pub(super) snapshots: watch::Sender<TankTelemetryDto>,
    pub(super) ph: watch::Sender<Option<PhSample>>,
    pub(super) valve: FakeValve,
    pub(super) service: Arc<TestService>,
    pub(super) store: VolatileCo2Store,
    pub(super) republish: Arc<Notify>,
    pub(super) heartbeat: BeatProbe,
}

impl Loop {
    pub(super) fn send_ph(&self, ph: f32) {
        self.ph.send_replace(Some(PhSample {
            ph: Some(ph),
            measured_at: Instant::now(),
        }));
    }

    pub(super) fn send_failed_ph(&self) {
        self.ph.send_replace(Some(PhSample {
            ph: None,
            measured_at: Instant::now(),
        }));
    }

    pub(super) fn send_snapshot(&self) {
        self.snapshots.send_replace(running());
    }

    pub(super) fn feed(&self, ph: f32) {
        self.send_ph(ph);
        self.send_snapshot();
    }

    pub(super) async fn forget_republish(&self) {
        settle().await;
        let _ = tokio::time::timeout(Duration::ZERO, self.republish.notified()).await;
    }
}

pub(super) fn spawn_loop() -> Loop {
    spawn_at(NOON_IN_JUNE)
}

pub(super) fn spawn_at(time: LocalTime) -> Loop {
    let healthy = PhSample {
        ph: Some(6.8),
        measured_at: Instant::now(),
    };

    spawn(time, Some(healthy))
}

pub(super) fn spawn_with(initial_ph: Option<PhSample>) -> Loop {
    spawn(NOON_IN_JUNE, initial_ph)
}

fn spawn(time: LocalTime, initial_ph: Option<PhSample>) -> Loop {
    let (snapshots, snapshot_rx) = watch::channel(running());
    let (ph, ph_rx) = watch::channel(initial_ph);
    let valve = FakeValve::default();
    let store = VolatileCo2Store::default();
    let service = service_on(&store);
    let republish = Arc::new(Notify::new());
    let (heartbeat, probe) = BeatProbe::heartbeat(LoopName::Co2);

    tokio::spawn(co2_loop(
        Co2Controller::new(valve.clone(), Arc::clone(&service)),
        snapshot_rx,
        ph_rx,
        FixedClock(time),
        TIMING,
        service.change_signal(),
        Arc::clone(&republish),
        heartbeat,
    ));

    Loop {
        snapshots,
        ph,
        valve,
        service,
        store,
        republish,
        heartbeat: probe,
    }
}

pub(super) async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

pub(super) async fn expect_republish(republish: &Notify) {
    tokio::time::timeout(Duration::from_secs(1), republish.notified())
        .await
        .expect("the loop must request a republish");
}

pub(super) async fn expect_quiet(republish: &Notify) {
    let quiet = tokio::time::timeout(Duration::from_millis(500), republish.notified()).await;

    assert!(
        quiet.is_err(),
        "a republish here would feed back into the loop"
    );
}
