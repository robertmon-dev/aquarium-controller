use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::LocalSet;
use tokio::time::Instant;

use super::{output, snapshot, FakeHardware, LIMITS};
use crate::application::debug::{debug_loop, DebugOutputs, DebugSources, DebugTiming};
use crate::application::supervision::BeatProbe;
use crate::application::{DrainedFeed, FloatFeed};
use crate::domain::debug::{DebugBlocker, DebugOutput, FULL_LEVEL};
use crate::domain::floats::{FloatRole, FloatSnapshot};
use crate::domain::flood::FloodProbes;
use crate::domain::heater::HeaterId;
use crate::domain::pump::PumpId;
use crate::domain::supervision::LoopName;
use crate::domain::water::WaterLevelRole;
use crate::ports::inbound::DebugControl;
use crate::ports::outbound::{
    FloatSample, FloodProbeSource, LevelSample, PhSample, TemperatureSample, WaterLevelSource,
};

const TIMING: DebugTiming = DebugTiming {
    interval: Duration::from_secs(1),
    level_stale: Duration::from_secs(10),
    temperature_stale: Duration::from_secs(6),
    ph_stale: Duration::from_secs(10),
};

const PH_FLOOR: f32 = 6.4;

#[derive(Clone, Default)]
struct Flood(Rc<Cell<Option<FloodProbes>>>);

impl FloodProbeSource for Flood {
    fn probes(&self) -> Option<FloodProbes> {
        self.0.get()
    }
}

#[derive(Clone)]
struct Levels(Rc<Cell<Option<Instant>>>);

impl WaterLevelSource for Levels {
    fn levels(&self) -> Option<LevelSample> {
        self.0.get().map(|measured_at| LevelSample {
            levels: snapshot(&[WaterLevelRole::SumpPump, WaterLevelRole::SumpReserve]),
            measured_at,
        })
    }
}

fn temperature_at(at: Instant) -> Option<TemperatureSample> {
    Some(TemperatureSample {
        tank_celsius: Some(25.0),
        sump_celsius: Some(25.0),
        measured_at: at,
    })
}

fn ph_at(ph: f32, at: Instant) -> Option<PhSample> {
    Some(PhSample {
        ph: Some(ph),
        measured_at: at,
    })
}

async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_loop_feeds_fresh_readings_and_counts_heartbeats() {
    LocalSet::new()
        .run_until(async {
            let service = Arc::new(DebugOutputs::new(FakeHardware::default(), LIMITS));
            let levels = Levels(Rc::new(Cell::new(Some(Instant::now()))));
            let (_temperature_tx, temperature) = watch::channel(temperature_at(Instant::now()));
            let (_ph_tx, ph) = watch::channel(ph_at(7.0, Instant::now()));
            let (heartbeat, probe) = BeatProbe::heartbeat(LoopName::Debug);

            tokio::task::spawn_local(debug_loop(
                Arc::clone(&service),
                DebugSources {
                    flood: Flood::default(),
                    levels: levels.clone(),
                    floats: FloatFeed::default(),
                    drained: DrainedFeed::default(),
                    temperature,
                    cutoff_celsius: 30.0,
                    ph,
                    ph_floor: PH_FLOOR,
                },
                TIMING,
                heartbeat,
            ));
            settle().await;

            assert!(service
                .set(DebugOutput::Pump(PumpId::Return), FULL_LEVEL, None)
                .is_ok());
            assert!(service
                .set(DebugOutput::Heater(HeaterId::Tank), FULL_LEVEL, None)
                .is_ok());
            assert!(service.set(DebugOutput::Co2, FULL_LEVEL, None).is_ok());
            tokio::time::sleep(TIMING.interval.mul_f32(3.5)).await;
            assert!(probe.count() >= 4, "beats: {}", probe.count());
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn stale_levels_and_temperatures_count_as_unavailable() {
    LocalSet::new()
        .run_until(async {
            let service = Arc::new(DebugOutputs::new(FakeHardware::default(), LIMITS));
            let levels = Levels(Rc::new(Cell::new(Some(Instant::now()))));
            let (_temperature_tx, temperature) = watch::channel(temperature_at(Instant::now()));
            let (_ph_tx, ph) = watch::channel(ph_at(7.0, Instant::now()));

            tokio::task::spawn_local(debug_loop(
                Arc::clone(&service),
                DebugSources {
                    flood: Flood::default(),
                    levels,
                    floats: FloatFeed::default(),
                    drained: DrainedFeed::default(),
                    temperature,
                    cutoff_celsius: 30.0,
                    ph,
                    ph_floor: PH_FLOOR,
                },
                TIMING,
                BeatProbe::heartbeat(LoopName::Debug).0,
            ));

            tokio::time::sleep(Duration::from_secs(11)).await;
            settle().await;

            let blocked = service.state().interlocks.blocked;
            assert!(blocked.iter().any(
                |entry| entry.id == "return" && entry.reason == DebugBlocker::LevelsUnavailable
            ));
            assert!(blocked
                .iter()
                .any(|entry| entry.id == "tank"
                    && entry.reason == DebugBlocker::TemperatureUnavailable));
            assert!(blocked
                .iter()
                .any(|entry| entry.id == "valve" && entry.reason == DebugBlocker::PhUnavailable));
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_leak_seen_by_the_loop_switches_the_return_pump_off() {
    LocalSet::new()
        .run_until(async {
            let service = Arc::new(DebugOutputs::new(FakeHardware::default(), LIMITS));
            let flood = Flood::default();
            let levels = Levels(Rc::new(Cell::new(Some(Instant::now()))));
            let (_temperature_tx, temperature) = watch::channel(temperature_at(Instant::now()));
            let (_ph_tx, ph) = watch::channel(ph_at(7.0, Instant::now()));

            tokio::task::spawn_local(debug_loop(
                Arc::clone(&service),
                DebugSources {
                    flood: flood.clone(),
                    levels,
                    floats: FloatFeed::default(),
                    drained: DrainedFeed::default(),
                    temperature,
                    cutoff_celsius: 30.0,
                    ph,
                    ph_floor: PH_FLOOR,
                },
                TIMING,
                BeatProbe::heartbeat(LoopName::Debug).0,
            ));
            settle().await;
            service
                .set(DebugOutput::Pump(PumpId::Return), FULL_LEVEL, None)
                .unwrap();

            flood.0.set(Some(FloodProbes {
                reservoir: false,
                sump: true,
            }));
            tokio::time::sleep(Duration::from_secs(1)).await;
            settle().await;

            assert!(!output(&service.state(), DebugOutput::Pump(PumpId::Return)).on);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_low_ph_seen_by_the_loop_closes_the_co2_valve() {
    LocalSet::new()
        .run_until(async {
            let service = Arc::new(DebugOutputs::new(FakeHardware::default(), LIMITS));
            let levels = Levels(Rc::new(Cell::new(Some(Instant::now()))));
            let (_temperature_tx, temperature) = watch::channel(temperature_at(Instant::now()));
            let (ph_tx, ph) = watch::channel(ph_at(7.0, Instant::now()));

            tokio::task::spawn_local(debug_loop(
                Arc::clone(&service),
                DebugSources {
                    flood: Flood::default(),
                    levels,
                    floats: FloatFeed::default(),
                    drained: DrainedFeed::default(),
                    temperature,
                    cutoff_celsius: 30.0,
                    ph,
                    ph_floor: PH_FLOOR,
                },
                TIMING,
                BeatProbe::heartbeat(LoopName::Debug).0,
            ));
            settle().await;
            service
                .set(DebugOutput::Pump(PumpId::Return), FULL_LEVEL, None)
                .unwrap();
            service.set(DebugOutput::Co2, FULL_LEVEL, None).unwrap();

            ph_tx.send_replace(ph_at(6.1, Instant::now()));
            tokio::time::sleep(Duration::from_secs(1)).await;
            settle().await;

            let state = service.state();
            assert!(!output(&state, DebugOutput::Co2).on);
            assert!(output(&state, DebugOutput::Pump(PumpId::Return)).on);
            assert!(state
                .interlocks
                .blocked
                .iter()
                .any(|entry| entry.id == "valve" && entry.reason == DebugBlocker::PhLow));
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_float_tripped_mid_run_switches_the_return_pump_off() {
    LocalSet::new()
        .run_until(async {
            let service = Arc::new(DebugOutputs::new(FakeHardware::default(), LIMITS));
            let levels = Levels(Rc::new(Cell::new(Some(Instant::now()))));
            let (_temperature_tx, temperature) = watch::channel(temperature_at(Instant::now()));
            let (_ph_tx, ph) = watch::channel(ph_at(7.0, Instant::now()));
            let (floats_tx, floats) = watch::channel(Some(FloatSample {
                floats: FloatSnapshot::default(),
                measured_at: Instant::now(),
            }));

            tokio::task::spawn_local(debug_loop(
                Arc::clone(&service),
                DebugSources {
                    flood: Flood::default(),
                    levels: levels.clone(),
                    floats: FloatFeed::new(floats, Duration::from_secs(10)),
                    drained: DrainedFeed::default(),
                    temperature,
                    cutoff_celsius: 30.0,
                    ph,
                    ph_floor: PH_FLOOR,
                },
                TIMING,
                BeatProbe::heartbeat(LoopName::Debug).0,
            ));
            settle().await;
            service
                .set(DebugOutput::Pump(PumpId::Return), FULL_LEVEL, None)
                .unwrap();

            floats_tx.send_replace(Some(FloatSample {
                floats: FloatSnapshot::with(&[FloatRole::SumpMin]),
                measured_at: Instant::now(),
            }));
            levels.0.set(Some(Instant::now()));
            tokio::time::sleep(Duration::from_secs(1)).await;
            settle().await;

            let state = service.state();
            assert!(!output(&state, DebugOutput::Pump(PumpId::Return)).on);
            assert!(state
                .interlocks
                .blocked
                .iter()
                .any(|entry| entry.id == "return" && entry.reason == DebugBlocker::FloatSumpMin));
        })
        .await;
}
