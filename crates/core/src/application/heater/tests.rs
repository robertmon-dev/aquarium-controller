use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::adapters::outbound::memory::VolatileHeaterStore;
use crate::application::drained::DrainedFeed;
use crate::application::floats::FloatFeed;
use crate::application::supervision::BeatProbe;
use crate::domain::floats::{FloatRole, FloatSnapshot};
use crate::domain::heater::{HeaterFault, HeaterMode, HeaterSettingsPatch, ZoneSettings};
use crate::domain::storage::{RecordFault, StorageFault};
use crate::domain::supervision::LoopName;
use crate::ports::inbound::{HeaterControl, HeaterSettingsError};
use crate::ports::outbound::FloatSample;
use crate::ports::outbound::HeaterOutputs;
use crate::ports::outbound::HeaterStatusSource;
use crate::ports::outbound::RecordError;
use crate::ports::outbound::TemperatureSample;
use crate::protocol::settings_record::HEATER_RECORD_KEY;
use tokio::sync::{watch, Notify};

fn defaults() -> HeaterSettings {
    HeaterSettings {
        tank: ZoneSettings {
            target_celsius: 27.0,
            hysteresis_celsius: 0.5,
        },
        sump: ZoneSettings {
            target_celsius: 26.0,
            hysteresis_celsius: 0.5,
        },
        cutoff_celsius: 30.0,
    }
}

#[derive(Default)]
struct FakePersistence {
    stored: Mutex<Option<HeaterSettings>>,
    fail: bool,
}

impl FakePersistence {
    fn holding(settings: HeaterSettings) -> Arc<Self> {
        Arc::new(Self {
            stored: Mutex::new(Some(settings)),
            fail: false,
        })
    }

    fn broken() -> Arc<Self> {
        Arc::new(Self {
            stored: Mutex::new(None),
            fail: true,
        })
    }

    fn stored(&self) -> Option<HeaterSettings> {
        *self.stored.lock().unwrap()
    }
}

impl HeaterPersistence for Arc<FakePersistence> {
    fn load(&self) -> Result<Option<HeaterSettings>, RecordError> {
        if self.fail {
            return Err(RecordError::Unreadable("broken"));
        }

        Ok(self.stored())
    }

    fn store(&self, value: &HeaterSettings) -> Result<(), &'static str> {
        if self.fail {
            return Err("fake: NVS is full");
        }

        *self.stored.lock().unwrap() = Some(*value);
        Ok(())
    }
}

fn service() -> HeaterService<Arc<FakePersistence>> {
    HeaterService::new(defaults(), Arc::new(FakePersistence::default()))
}

#[tokio::test(start_paused = true)]
async fn nothing_stored_means_the_defaults() {
    assert_eq!(service().settings(), defaults());
}

#[tokio::test(start_paused = true)]
async fn stored_settings_win_over_the_defaults() {
    let mut stored = defaults();
    stored.cutoff_celsius = 29.0;

    let service = HeaterService::new(defaults(), FakePersistence::holding(stored));

    assert_eq!(service.settings(), stored);
}

#[tokio::test(start_paused = true)]
async fn stored_settings_that_fail_validation_are_ignored() {
    let mut stored = defaults();
    stored.cutoff_celsius = 20.0;

    let service = HeaterService::new(defaults(), FakePersistence::holding(stored));

    assert_eq!(service.settings(), defaults());
}

#[tokio::test(start_paused = true)]
async fn a_patch_is_merged_validated_and_persisted() {
    let persistence = Arc::new(FakePersistence::default());
    let service = HeaterService::new(defaults(), Arc::clone(&persistence));

    let applied = service
        .apply_settings(HeaterSettingsPatch {
            cutoff_celsius: Some(29.5),
            ..HeaterSettingsPatch::default()
        })
        .expect("a valid patch");

    assert_eq!(applied.cutoff_celsius, 29.5);
    assert_eq!(applied.tank, defaults().tank);
    assert_eq!(service.settings(), applied);
    assert_eq!(persistence.stored(), Some(applied));
}

#[tokio::test(start_paused = true)]
async fn an_invalid_patch_changes_nothing() {
    let service = service();

    let result = service.apply_settings(HeaterSettingsPatch {
        cutoff_celsius: Some(26.5),
        ..HeaterSettingsPatch::default()
    });

    assert!(matches!(result, Err(HeaterSettingsError::Invalid(_))));
    assert_eq!(service.settings(), defaults());
}

#[tokio::test(start_paused = true)]
async fn a_failed_write_keeps_the_previous_settings() {
    let service = HeaterService::new(defaults(), FakePersistence::broken());

    let result = service.apply_settings(HeaterSettingsPatch {
        cutoff_celsius: Some(29.5),
        ..HeaterSettingsPatch::default()
    });

    assert!(matches!(result, Err(HeaterSettingsError::NotPersisted(_))));
    assert_eq!(service.settings(), defaults());
}

#[tokio::test(start_paused = true)]
async fn status_is_unavailable_until_the_controller_records_a_tick() {
    let service = service();

    let status = service.heater_status();

    assert_eq!(status.tank.fault, Some(HeaterFault::Unavailable));
    assert!(!status.tank.active);
    assert_eq!(status.tank.target_celsius, 27.0);
    assert_eq!(status.sump.target_celsius, 26.0);
}

#[tokio::test(start_paused = true)]
async fn recorded_outputs_show_up_in_the_status() {
    let service = service();

    assert!(service.record(HeaterId::Tank, true, None));
    assert!(service.record(HeaterId::Sump, false, Some(HeaterFault::SensorFault)));

    let status = service.status();
    assert!(status.tank.active);
    assert_eq!(status.tank.fault, None);
    assert_eq!(status.sump.fault, Some(HeaterFault::SensorFault));
    assert!(service.is_on(HeaterId::Tank));
}

#[tokio::test(start_paused = true)]
async fn recording_the_same_output_twice_is_not_a_change() {
    let service = service();
    service.record(HeaterId::Tank, true, None);

    assert!(!service.record(HeaterId::Tank, true, None));
    assert!(service.record(HeaterId::Tank, false, None));
}

#[tokio::test(start_paused = true)]
async fn an_on_override_expires_after_its_duration() {
    let service = service();

    let status = service
        .set_override(HeaterId::Tank, OverrideState::On, Some(600))
        .expect("valid override");

    assert_eq!(status.mode, HeaterMode::ManualOn);
    assert_eq!(status.override_expires_in_s, Some(600));
    assert_eq!(
        service.active_override(HeaterId::Tank),
        Some(OverrideState::On)
    );

    tokio::time::advance(Duration::from_secs(599)).await;
    assert_eq!(service.status().tank.override_expires_in_s, Some(1));

    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(service.active_override(HeaterId::Tank), None);
    assert_eq!(service.status().tank.mode, HeaterMode::Auto);
}

#[tokio::test(start_paused = true)]
async fn an_off_override_without_duration_lasts_until_cleared() {
    let service = service();
    service
        .set_override(HeaterId::Sump, OverrideState::Off, None)
        .expect("valid override");

    tokio::time::advance(Duration::from_secs(86_400 * 30)).await;

    let status = service.status().sump;
    assert_eq!(status.mode, HeaterMode::ManualOff);
    assert_eq!(status.override_expires_in_s, None);

    service.clear_override(HeaterId::Sump);
    assert_eq!(service.status().sump.mode, HeaterMode::Auto);
}

#[tokio::test(start_paused = true)]
async fn an_invalid_override_is_refused_and_not_stored() {
    let service = service();

    assert!(service
        .set_override(HeaterId::Tank, OverrideState::On, None)
        .is_err());
    assert_eq!(service.active_override(HeaterId::Tank), None);
}

#[tokio::test(start_paused = true)]
async fn overrides_and_settings_wake_the_change_signal() {
    let service = service();
    let signal = service.change_signal();

    service
        .set_override(HeaterId::Tank, OverrideState::Off, None)
        .unwrap();
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("set_override must notify");

    service.clear_override(HeaterId::Tank);
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("clear_override must notify");

    service
        .apply_settings(HeaterSettingsPatch::default())
        .unwrap();
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("apply_settings must notify");
}

#[tokio::test(start_paused = true)]
async fn recording_one_heater_leaves_the_other_unavailable() {
    let service = service();
    service.record(HeaterId::Tank, true, None);

    assert_eq!(service.status().sump.fault, Some(HeaterFault::Unavailable));
    assert!(service.record(HeaterId::Sump, false, None));
}

#[tokio::test(start_paused = true)]
async fn an_off_override_with_a_duration_expires_back_to_auto() {
    let service = service();
    service
        .set_override(HeaterId::Tank, OverrideState::Off, Some(60))
        .unwrap();

    assert_eq!(service.status().tank.mode, HeaterMode::ManualOff);

    tokio::time::advance(Duration::from_secs(60)).await;
    assert_eq!(service.status().tank.mode, HeaterMode::Auto);
}

#[tokio::test(start_paused = true)]
async fn an_override_on_one_heater_leaves_the_other_in_auto() {
    let service = service();
    service
        .set_override(HeaterId::Tank, OverrideState::Off, None)
        .unwrap();

    assert_eq!(service.status().sump.mode, HeaterMode::Auto);
    assert_eq!(service.active_override(HeaterId::Sump), None);
}

#[tokio::test(start_paused = true)]
async fn an_override_before_any_record_is_manual_and_unavailable() {
    let service = service();

    let status = service
        .set_override(HeaterId::Tank, OverrideState::Off, None)
        .unwrap();

    assert_eq!(status.mode, HeaterMode::ManualOff);
    assert_eq!(status.fault, Some(HeaterFault::Unavailable));
}

#[tokio::test(start_paused = true)]
async fn remaining_seconds_round_up_so_an_active_override_never_reads_zero() {
    let service = service();
    service
        .set_override(HeaterId::Tank, OverrideState::On, Some(600))
        .unwrap();

    tokio::time::advance(Duration::from_millis(599_500)).await;

    assert_eq!(service.status().tank.override_expires_in_s, Some(1));
}

#[derive(Clone, Default)]
struct FakeOutputs {
    log: Arc<Mutex<Vec<(HeaterId, bool)>>>,
    pins: Arc<Mutex<[bool; 2]>>,
    refusing_off: Arc<Mutex<Option<HeaterId>>>,
    stuck: Option<HeaterId>,
    broken: bool,
}

impl FakeOutputs {
    fn stuck(id: HeaterId) -> Self {
        Self {
            stuck: Some(id),
            ..Self::default()
        }
    }

    fn broken() -> Self {
        Self {
            broken: true,
            ..Self::default()
        }
    }

    fn pin(&self, id: HeaterId) -> bool {
        self.pins.lock().unwrap()[id.index()]
    }

    fn refuse_off(&self, id: Option<HeaterId>) {
        *self.refusing_off.lock().unwrap() = id;
    }

    fn writes(&self, id: HeaterId) -> Vec<bool> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|(heater, _)| *heater == id)
            .map(|(_, on)| *on)
            .collect()
    }

    fn last(&self, id: HeaterId) -> Option<bool> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(heater, _)| *heater == id)
            .map(|(_, on)| *on)
    }
}

impl HeaterOutputs for FakeOutputs {
    fn set(&mut self, id: HeaterId, on: bool) -> Result<(), &'static str> {
        self.log.lock().unwrap().push((id, on));

        let refused_off = !on && *self.refusing_off.lock().unwrap() == Some(id);

        if self.broken || (on && self.stuck == Some(id)) || refused_off {
            Err("fake: the SSR pin is stuck")
        } else {
            self.pins.lock().unwrap()[id.index()] = on;
            Ok(())
        }
    }
}

type TestService = HeaterService<VolatileHeaterStore>;

fn shared_service() -> Arc<TestService> {
    Arc::new(HeaterService::new(
        defaults(),
        VolatileHeaterStore::default(),
    ))
}

fn snapshot(tank: Option<f32>, sump: Option<f32>) -> TemperatureSample {
    TemperatureSample {
        tank_celsius: tank,
        sump_celsius: sump,
        measured_at: Instant::now(),
    }
}

#[tokio::test(start_paused = true)]
async fn a_cold_tank_and_a_warm_sump_drive_their_own_heaters() {
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service));

    controller.tick(Some(&snapshot(Some(26.0), Some(26.5))));

    assert_eq!(outputs.last(HeaterId::Tank), Some(true));
    assert_eq!(outputs.last(HeaterId::Sump), Some(false));

    let status = service.status();
    assert!(status.tank.active);
    assert!(!status.sump.active);
    assert_eq!(status.tank.fault, None);
}

#[tokio::test(start_paused = true)]
async fn the_hysteresis_band_holds_across_ticks() {
    let outputs = FakeOutputs::default();
    let mut controller = HeaterController::new(outputs.clone(), shared_service());

    controller.tick(Some(&snapshot(Some(26.4), Some(26.0))));
    assert_eq!(outputs.last(HeaterId::Tank), Some(true));

    controller.tick(Some(&snapshot(Some(26.8), Some(26.0))));
    assert_eq!(outputs.last(HeaterId::Tank), Some(true));

    controller.tick(Some(&snapshot(Some(27.0), Some(26.0))));
    assert_eq!(outputs.last(HeaterId::Tank), Some(false));

    controller.tick(Some(&snapshot(Some(26.8), Some(26.0))));
    assert_eq!(outputs.last(HeaterId::Tank), Some(false));
}

#[tokio::test(start_paused = true)]
async fn the_cutoff_beats_a_manual_on_override() {
    let outputs = FakeOutputs::default();
    let service = shared_service();
    service
        .set_override(HeaterId::Tank, OverrideState::On, Some(600))
        .unwrap();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service));

    controller.tick(Some(&snapshot(Some(30.5), Some(26.0))));

    assert_eq!(outputs.last(HeaterId::Tank), Some(false));
    let status = service.status().tank;
    assert_eq!(status.mode, HeaterMode::ManualOn);
    assert_eq!(status.fault, Some(HeaterFault::OverTemperature));
    assert!(!status.active);
}

#[tokio::test(start_paused = true)]
async fn no_snapshot_turns_both_heaters_off_with_a_sensor_fault() {
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service));
    controller.tick(Some(&snapshot(Some(20.0), Some(20.0))));

    controller.tick(None);

    for id in HeaterId::ALL {
        assert_eq!(outputs.last(id), Some(false));
        assert_eq!(
            service.status().get(id).fault,
            Some(HeaterFault::SensorFault)
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_stuck_output_is_driven_off_and_reported_inactive() {
    let outputs = FakeOutputs::stuck(HeaterId::Tank);
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service));

    controller.tick(Some(&snapshot(Some(20.0), Some(20.0))));

    assert_eq!(outputs.last(HeaterId::Tank), Some(false));
    assert!(!service.status().tank.active);
    assert!(service.status().sump.active);
    assert_eq!(service.status().tank.fault, Some(HeaterFault::OutputError));
    assert_eq!(service.status().sump.fault, None);
    assert!(!controller.tick(Some(&snapshot(Some(20.0), Some(20.0)))));
}

#[tokio::test(start_paused = true)]
async fn an_output_that_fails_even_to_turn_off_is_reported_inactive() {
    let outputs = FakeOutputs::broken();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service));

    controller.tick(Some(&snapshot(Some(20.0), Some(20.0))));

    let status = service.status();
    assert!(!status.tank.active);
    assert!(!status.sump.active);
    assert_eq!(status.tank.fault, Some(HeaterFault::OutputError));
    assert_eq!(status.sump.fault, Some(HeaterFault::OutputError));
}

#[tokio::test(start_paused = true)]
async fn a_refused_off_write_reports_the_heater_still_on_and_retries_off_every_tick() {
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service));
    controller.tick(Some(&snapshot(Some(20.0), Some(27.0))));
    assert!(outputs.pin(HeaterId::Tank));

    outputs.refuse_off(Some(HeaterId::Tank));
    assert!(controller.tick(Some(&snapshot(Some(27.5), Some(27.0)))));

    assert!(outputs.pin(HeaterId::Tank));
    let status = service.status().tank;
    assert!(status.active);
    assert_eq!(status.fault, Some(HeaterFault::OutputError));

    let before = outputs.writes(HeaterId::Tank).len();
    controller.tick(Some(&snapshot(Some(20.0), Some(27.0))));
    assert_eq!(&outputs.writes(HeaterId::Tank)[before..], &[false]);
    assert_eq!(service.status().tank.fault, Some(HeaterFault::OutputError));
    assert!(service.status().tank.active);

    outputs.refuse_off(None);
    controller.tick(Some(&snapshot(Some(27.5), Some(27.0))));

    assert!(!outputs.pin(HeaterId::Tank));
    let status = service.status().tank;
    assert!(!status.active);
    assert_eq!(status.fault, None);
}

#[tokio::test(start_paused = true)]
async fn a_refused_off_on_a_safety_trip_is_reported_as_an_output_error() {
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service));
    controller.tick(Some(&snapshot(Some(20.0), Some(27.0))));

    outputs.refuse_off(Some(HeaterId::Tank));
    controller.tick(None);

    let status = service.status().tank;
    assert!(status.active);
    assert_eq!(status.fault, Some(HeaterFault::OutputError));
}

#[tokio::test(start_paused = true)]
async fn tick_reports_a_change_only_when_an_output_or_fault_moved() {
    let mut controller = HeaterController::new(FakeOutputs::default(), shared_service());

    assert!(controller.tick(Some(&snapshot(Some(20.0), Some(20.0)))));
    assert!(!controller.tick(Some(&snapshot(Some(20.5), Some(20.5)))));
    assert!(controller.tick(Some(&snapshot(Some(28.0), Some(20.5)))));
}

#[tokio::test(start_paused = true)]
async fn ssr_probe_retries_off_before_switching_to_the_other_heater() {
    let pins = FakeOutputs::default();
    pins.refuse_off(Some(HeaterId::Tank));
    let mut outputs = pins.clone();
    let period = Duration::from_secs(2);
    let task = tokio::spawn(async move { probe_heaters(&mut outputs, period).await });
    for _ in 0..5 {
        tokio::time::sleep(period).await;
    }
    assert!(pins.pin(HeaterId::Tank));
    assert!(
        pins.writes(HeaterId::Tank)
            .iter()
            .filter(|&&on| !on)
            .count()
            >= 2
    );
    assert!(pins.writes(HeaterId::Sump).is_empty());

    pins.refuse_off(None);
    tokio::time::timeout(period * 3, async {
        while !pins.pin(HeaterId::Sump) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("sump test starts after tank OFF succeeds");
    assert!(!pins.pin(HeaterId::Tank));
    task.abort();
}

const WATCHDOG: Duration = Duration::from_secs(6);

struct Loop {
    snapshots: watch::Sender<TankTelemetryDto>,
    tx: watch::Sender<Option<TemperatureSample>>,
    outputs: FakeOutputs,
    service: Arc<TestService>,
    republish: Arc<Notify>,
    heartbeat: BeatProbe,
    handle: tokio::task::JoinHandle<()>,
}

fn spawn_loop() -> Loop {
    let (tx, rx) = watch::channel(None);
    let (snapshots, telemetry) = watch::channel(TankTelemetryDto::empty());
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let republish = Arc::new(Notify::new());
    let (heartbeat, probe) = BeatProbe::heartbeat(LoopName::Heaters);

    let handle = tokio::spawn(heater_loop(
        HeaterController::new(outputs.clone(), Arc::clone(&service)),
        HeaterInputs {
            temperatures: rx,
            snapshots: telemetry,
        },
        Divergence {
            celsius: 2.0,
            duration: Duration::from_secs(600),
        },
        service.change_signal(),
        Arc::clone(&republish),
        WATCHDOG,
        heartbeat,
    ));

    Loop {
        snapshots,
        tx,
        outputs,
        service,
        republish,
        heartbeat: probe,
        handle,
    }
}

#[tokio::test(start_paused = true)]
async fn an_uncertain_heater_retries_off_without_new_samples() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(28.0))));
    expect_republish(&subject.republish).await;
    assert!(subject.outputs.pin(HeaterId::Tank));

    subject.outputs.refuse_off(Some(HeaterId::Tank));
    subject
        .tx
        .send_replace(Some(snapshot(Some(28.0), Some(28.0))));
    expect_republish(&subject.republish).await;
    assert!(subject.outputs.pin(HeaterId::Tank));
    let failed = subject.outputs.writes(HeaterId::Tank).len();

    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert!(subject.outputs.writes(HeaterId::Tank).len() >= failed + 2);

    subject.outputs.refuse_off(None);
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    assert!(!subject.outputs.pin(HeaterId::Tank));
    assert_eq!(subject.service.status().tank.fault, None);
}

#[tokio::test(start_paused = true)]
async fn the_heater_loop_beats_without_samples() {
    let subject = spawn_loop();
    tokio::task::yield_now().await;
    let first = subject.heartbeat.count();

    tokio::time::sleep(WATCHDOG * 3).await;

    assert!(subject.heartbeat.count() >= first + 15);
}

async fn expect_republish(republish: &Notify) {
    tokio::time::timeout(Duration::from_secs(1), republish.notified())
        .await
        .expect("the loop must request a republish");
}

#[tokio::test(start_paused = true)]
async fn a_fresh_snapshot_drives_the_outputs_and_requests_a_republish() {
    let subject = spawn_loop();

    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(27.0))));
    expect_republish(&subject.republish).await;

    assert_eq!(subject.outputs.last(HeaterId::Tank), Some(true));
    assert_eq!(subject.outputs.last(HeaterId::Sump), Some(false));
}

#[tokio::test(start_paused = true)]
async fn the_other_zones_cutoff_turns_off_an_active_manual_override() {
    for (id, tank, sump) in [(HeaterId::Tank, 28.0, 30.0), (HeaterId::Sump, 30.0, 28.0)] {
        let subject = spawn_loop();
        subject
            .tx
            .send_replace(Some(snapshot(Some(28.0), Some(28.0))));
        expect_republish(&subject.republish).await;

        subject
            .service
            .set_override(id, OverrideState::On, Some(60))
            .unwrap();
        expect_republish(&subject.republish).await;
        assert!(subject.outputs.pin(id));

        subject
            .tx
            .send_replace(Some(snapshot(Some(tank), Some(sump))));
        expect_republish(&subject.republish).await;
        for heater in HeaterId::ALL {
            assert!(!subject.outputs.pin(heater));
            assert_eq!(
                subject.service.status().get(heater).fault,
                Some(HeaterFault::OverTemperature)
            );
        }
        assert_eq!(subject.service.status().get(id).mode, HeaterMode::ManualOn);

        subject
            .tx
            .send_replace(Some(snapshot(Some(29.9), Some(29.9))));
        expect_republish(&subject.republish).await;
        assert!(subject.outputs.pin(id));
        assert_eq!(subject.service.status().get(id).fault, None);
    }
}

#[test]
fn an_interruption_before_the_trip_requires_a_full_new_interval() {
    let duration = Duration::from_secs(600);
    let config = Divergence {
        celsius: 2.0,
        duration,
    };
    let start = Instant::now();
    let apart = snapshot(Some(23.0), Some(26.0));
    for (tank, confirmed) in [
        (Some(24.0), true),
        (None, true),
        (Some(f32::NAN), true),
        (Some(23.0), false),
    ] {
        let mut watch = DivergenceWatch::default();
        watch.update(config, Some(&apart), true, start);
        watch.update(
            config,
            Some(&snapshot(tank, Some(26.0))),
            confirmed,
            start + duration,
        );
        assert!(!watch.tripped());
        assert_eq!(watch.deadline(), None);
        watch.update(config, Some(&apart), true, start + duration);
        assert_eq!(watch.deadline(), Some(start + duration * 2));
    }
}

async fn heater_readings(subject: &Loop, tank: Option<f32>, sump: Option<f32>, pump: Option<bool>) {
    if let Some(confirmed) = pump {
        subject
            .snapshots
            .send_modify(|s| s.pumps.return_confirmed = confirmed);
    }
    subject.tx.send_replace(Some(snapshot(tank, sump)));
    tokio::task::yield_now().await;
}

#[tokio::test(start_paused = true)]
async fn divergence_trips_at_ten_minutes_and_releases_only_with_agreement_and_circulation() {
    let subject = spawn_loop();
    for id in HeaterId::ALL {
        subject
            .service
            .set_override(id, OverrideState::On, Some(3600))
            .unwrap();
    }
    for _ in 0..119 {
        heater_readings(&subject, Some(23.0), Some(26.0), Some(true)).await;
        tokio::time::advance(Duration::from_secs(5)).await;
    }
    heater_readings(&subject, Some(23.0), Some(26.0), Some(true)).await;
    tokio::time::advance(Duration::from_secs(4)).await;
    tokio::task::yield_now().await;
    for id in HeaterId::ALL {
        assert!(subject.outputs.pin(id), "still heating at 599 seconds");
    }
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    for id in HeaterId::ALL {
        assert!(!subject.outputs.pin(id));
        assert_eq!(
            subject.service.status().get(id).fault,
            Some(HeaterFault::ProbeDivergence)
        );
    }
    for (tank, pump) in [(Some(24.4), true), (None, true), (Some(24.5), false)] {
        heater_readings(&subject, tank, Some(26.0), Some(pump)).await;
        assert!(!subject.outputs.pin(HeaterId::Tank));
        assert!(!subject.outputs.pin(HeaterId::Sump));
    }
    heater_readings(&subject, Some(24.5), Some(26.0), Some(true)).await;
    for id in HeaterId::ALL {
        assert!(subject.outputs.pin(id));
        assert_eq!(subject.service.status().get(id).fault, None);
    }
}

#[tokio::test(start_paused = true)]
async fn fresh_temperatures_alone_cannot_keep_pump_confirmation_alive() {
    let subject = spawn_loop();
    heater_readings(&subject, Some(23.0), Some(26.0), Some(true)).await;
    for _ in 0..121 {
        tokio::time::advance(Duration::from_secs(5)).await;
        heater_readings(&subject, Some(23.0), Some(26.0), None).await;
    }
    assert!(subject.outputs.pin(HeaterId::Tank));
    assert_eq!(subject.service.status().tank.fault, None);
}

#[tokio::test(start_paused = true)]
async fn silence_past_the_watchdog_turns_both_heaters_off() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(20.0))));
    expect_republish(&subject.republish).await;

    let early = tokio::time::timeout(
        WATCHDOG - Duration::from_millis(1),
        subject.republish.notified(),
    )
    .await;
    assert!(early.is_err(), "the watchdog must not fire early");

    tokio::time::timeout(Duration::from_millis(2), subject.republish.notified())
        .await
        .expect("the watchdog tick must request a republish");

    for id in HeaterId::ALL {
        assert_eq!(subject.outputs.last(id), Some(false));
        assert_eq!(
            subject.service.status().get(id).fault,
            Some(HeaterFault::SensorFault)
        );
    }
}

#[tokio::test(start_paused = true)]
async fn an_api_change_applies_at_once_to_the_latest_snapshot() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(20.0))));
    expect_republish(&subject.republish).await;

    subject
        .service
        .set_override(HeaterId::Tank, OverrideState::Off, None)
        .unwrap();
    expect_republish(&subject.republish).await;

    assert_eq!(subject.outputs.last(HeaterId::Tank), Some(false));
    assert_eq!(subject.outputs.last(HeaterId::Sump), Some(true));
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_snapshot_does_not_request_a_republish() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(20.0))));
    expect_republish(&subject.republish).await;

    subject
        .tx
        .send_replace(Some(snapshot(Some(20.1), Some(20.1))));

    let quiet = tokio::time::timeout(Duration::from_secs(1), subject.republish.notified()).await;
    assert!(
        quiet.is_err(),
        "a republish here would feed back into the loop"
    );
}

#[tokio::test(start_paused = true)]
async fn a_closed_telemetry_channel_leaves_both_heaters_off() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(20.0))));
    expect_republish(&subject.republish).await;

    drop(subject.tx);
    subject.handle.await.expect("the loop returns cleanly");

    for id in HeaterId::ALL {
        assert_eq!(subject.outputs.last(id), Some(false));
    }
}

#[tokio::test(start_paused = true)]
async fn an_api_wake_requests_a_republish_even_when_no_output_changes() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(20.0))));
    expect_republish(&subject.republish).await;

    subject
        .service
        .apply_settings(HeaterSettingsPatch::default())
        .unwrap();

    expect_republish(&subject.republish).await;
}

#[tokio::test(start_paused = true)]
async fn api_wakes_cannot_postpone_the_watchdog() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(20.0), Some(20.0))));
    expect_republish(&subject.republish).await;

    for round in 0..3 {
        tokio::time::advance(Duration::from_secs(2)).await;

        if round % 2 == 0 {
            subject
                .service
                .set_override(HeaterId::Tank, OverrideState::Off, None)
                .unwrap();
        } else {
            subject.service.clear_override(HeaterId::Tank);
        }

        expect_republish(&subject.republish).await;
    }

    tokio::time::advance(Duration::from_millis(1)).await;
    tokio::task::yield_now().await;

    for id in HeaterId::ALL {
        assert_eq!(subject.outputs.last(id), Some(false));
        assert_eq!(
            subject.service.status().get(id).fault,
            Some(HeaterFault::SensorFault)
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_timed_on_override_ends_on_time_without_a_new_sample() {
    let subject = spawn_loop();
    subject
        .tx
        .send_replace(Some(snapshot(Some(28.0), Some(28.0))));
    expect_republish(&subject.republish).await;

    subject
        .service
        .set_override(HeaterId::Tank, OverrideState::On, Some(1))
        .unwrap();
    expect_republish(&subject.republish).await;
    assert!(subject.service.status().tank.active);

    tokio::time::advance(Duration::from_millis(1_001)).await;
    tokio::task::yield_now().await;

    assert!(!subject.service.status().tank.active);
    assert_eq!(subject.outputs.last(HeaterId::Tank), Some(false));
    assert_eq!(subject.service.status().tank.mode, HeaterMode::Auto);
}

#[tokio::test(start_paused = true)]
async fn a_republished_sample_keeps_its_original_age() {
    let subject = spawn_loop();
    let cold = snapshot(Some(20.0), Some(20.0));
    subject.tx.send_replace(Some(cold));
    expect_republish(&subject.republish).await;
    assert!(subject.service.status().tank.active);

    tokio::time::advance(Duration::from_millis(1_900)).await;
    subject.tx.send_replace(Some(cold));
    tokio::task::yield_now().await;

    tokio::time::advance(Duration::from_millis(4_200)).await;
    tokio::task::yield_now().await;

    for id in HeaterId::ALL {
        assert_eq!(
            subject.service.status().get(id).fault,
            Some(HeaterFault::SensorFault)
        );
        assert!(!subject.service.status().get(id).active);
        assert_eq!(subject.outputs.last(id), Some(false));
    }
}

#[tokio::test(start_paused = true)]
async fn a_sample_that_arrives_already_stale_is_not_trusted() {
    let subject = spawn_loop();
    let measured = snapshot(Some(20.0), Some(20.0));

    tokio::time::advance(WATCHDOG).await;
    subject.tx.send_replace(Some(measured));
    tokio::task::yield_now().await;

    assert_eq!(
        subject.service.status().tank.fault,
        Some(HeaterFault::SensorFault)
    );
    assert_eq!(subject.outputs.last(HeaterId::Tank), Some(false));
}

fn stored_settings() -> HeaterSettings {
    HeaterSettings {
        tank: ZoneSettings {
            target_celsius: 25.0,
            hysteresis_celsius: 0.5,
        },
        cutoff_celsius: 29.0,
        ..defaults()
    }
}

fn cutoff_patch(cutoff: f32) -> HeaterSettingsPatch {
    HeaterSettingsPatch {
        cutoff_celsius: Some(cutoff),
        ..Default::default()
    }
}

fn service_on(store: &Arc<VolatileHeaterStore>) -> HeaterService<Arc<VolatileHeaterStore>> {
    HeaterService::new(defaults(), Arc::clone(store))
}

#[test]
fn unreadable_heater_settings_start_on_the_defaults_and_refuse_a_patch() {
    let store = Arc::new(VolatileHeaterStore::default());
    store.put(stored_settings());
    store.fail_reads(true);
    let service = service_on(&store);

    assert_eq!(service.settings(), defaults());
    assert!(matches!(
        service.apply_settings(cutoff_patch(29.5)),
        Err(HeaterSettingsError::NotPersisted(_))
    ));
    assert_eq!(service.settings(), defaults());
    assert_eq!(store.stored(), Some(stored_settings()));
}

#[test]
fn a_patch_after_recovery_lands_on_the_stored_heater_settings() {
    let store = Arc::new(VolatileHeaterStore::default());
    store.put(stored_settings());
    store.fail_reads(true);
    let service = service_on(&store);
    store.fail_reads(false);

    let applied = service.apply_settings(cutoff_patch(29.5)).unwrap();

    assert_eq!(
        applied,
        HeaterSettings {
            cutoff_celsius: 29.5,
            ..stored_settings()
        }
    );
    assert_eq!(service.settings(), applied);
    assert_eq!(store.stored(), Some(applied));
}

#[test]
fn damaged_heater_settings_are_replaced_by_the_next_patch() {
    let store = Arc::new(VolatileHeaterStore::default());
    store.damage(true);
    let service = service_on(&store);

    let applied = service.apply_settings(cutoff_patch(29.5)).unwrap();

    assert_eq!(
        applied,
        HeaterSettings {
            cutoff_celsius: 29.5,
            ..defaults()
        }
    );
    assert_eq!(store.stored(), Some(applied));
}

#[test]
fn heater_storage_faults_follow_the_settings_record() {
    let store = Arc::new(VolatileHeaterStore::default());
    store.fail_reads(true);
    let service = service_on(&store);

    assert_eq!(
        service.storage_faults(),
        vec![StorageFault {
            record: HEATER_RECORD_KEY,
            fault: RecordFault::Unreadable,
        }]
    );

    store.fail_reads(false);
    service.apply_settings(cutoff_patch(29.5)).unwrap();
    assert!(service.storage_faults().is_empty());
}

#[test]
fn stored_heater_settings_that_fail_validation_count_as_damaged() {
    let store = Arc::new(VolatileHeaterStore::default());
    store.put(HeaterSettings {
        cutoff_celsius: 50.0,
        ..defaults()
    });
    let service = service_on(&store);

    assert_eq!(service.settings(), defaults());
    assert_eq!(service.storage_faults()[0].fault, RecordFault::Damaged);
}

#[test]
fn an_invalid_heater_patch_on_an_unreadable_record_is_reported_as_invalid() {
    let store = Arc::new(VolatileHeaterStore::default());
    store.fail_reads(true);
    let service = service_on(&store);

    assert!(matches!(
        service.apply_settings(cutoff_patch(50.0)),
        Err(HeaterSettingsError::Invalid(_))
    ));
}

fn divergence_config() -> Divergence {
    Divergence {
        celsius: 2.0,
        duration: Duration::from_secs(600),
    }
}

fn trips_after(reading: impl Fn(u64) -> Option<f32>, seconds: u64) -> Option<u64> {
    let start = Instant::now();
    let mut watch = DivergenceWatch::default();
    (0..seconds).step_by(2).find(|&at| {
        watch.update(
            divergence_config(),
            Some(&snapshot(reading(at), Some(28.0))),
            true,
            start + Duration::from_secs(at),
        );
        watch.tripped()
    })
}

#[test]
fn occasional_lost_reads_do_not_postpone_the_divergence_trip() {
    let lossy = |at: u64| (at % 540 < 530).then_some(22.0);
    assert_eq!(trips_after(lossy, 3600), Some(600));
}

#[test]
fn a_probe_missing_for_longer_than_the_tolerance_restarts_the_interval() {
    let gap = |at: u64| (!(300..340).contains(&at)).then_some(22.0);
    assert_eq!(trips_after(gap, 3600), Some(940));
}

#[test]
fn a_probe_lost_at_the_deadline_trips_with_its_next_reading() {
    let blink = |at: u64| (!(596..610).contains(&at)).then_some(22.0);
    assert_eq!(trips_after(blink, 3600), Some(610));
}

#[tokio::test(start_paused = true)]
async fn unreadable_heater_settings_are_read_back_while_running() {
    let store = Arc::new(VolatileHeaterStore::default());
    store.put(stored_settings());
    store.fail_reads(true);
    let service = service_on(&store);
    assert_eq!(service.settings(), defaults());
    store.fail_reads(false);
    assert_eq!(service.settings(), defaults(), "not read again at once");

    tokio::time::advance(Duration::from_secs(10)).await;

    assert_eq!(service.settings(), stored_settings());
    assert!(service.storage_faults().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_tripped_sump_float_keeps_the_sump_heater_off() {
    let (floats, samples) = watch::channel(None);
    let publish = |tripped: &[FloatRole]| {
        floats.send_replace(Some(FloatSample {
            floats: FloatSnapshot::with(tripped),
            measured_at: Instant::now(),
        }));
    };
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service))
        .with_floats(FloatFeed::new(samples, Duration::from_secs(1)));
    let cold = snapshot(Some(20.0), Some(20.0));

    publish(&[]);
    controller.tick(Some(&cold));
    assert!(outputs.pin(HeaterId::Sump));

    publish(&[FloatRole::SumpMin]);
    controller.tick(Some(&cold));
    assert!(!outputs.pin(HeaterId::Sump));
    assert!(outputs.pin(HeaterId::Tank));
    assert_eq!(service.status().sump.fault, Some(HeaterFault::LowWater));
}

#[tokio::test(start_paused = true)]
async fn drained_forces_both_heaters_off() {
    let drained = DrainedFeed::default();
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service))
        .with_drained(drained.clone());
    let cold = snapshot(Some(20.0), Some(20.0));

    controller.tick(Some(&cold));
    assert!(outputs.pin(HeaterId::Tank));
    assert!(outputs.pin(HeaterId::Sump));

    drained.set(true);
    controller.tick(Some(&cold));

    for id in HeaterId::ALL {
        assert!(!outputs.pin(id));
        let status = service.status().get(id);
        assert!(!status.active);
        assert_eq!(status.fault, Some(HeaterFault::SystemDrained));
    }
}

#[tokio::test(start_paused = true)]
async fn manual_on_override_stays_off_while_drained() {
    let drained = DrainedFeed::default();
    drained.set(true);
    let outputs = FakeOutputs::default();
    let service = shared_service();
    service
        .set_override(HeaterId::Tank, OverrideState::On, Some(1200))
        .unwrap();
    service
        .set_override(HeaterId::Sump, OverrideState::On, Some(600))
        .unwrap();
    let mut controller =
        HeaterController::new(outputs.clone(), Arc::clone(&service)).with_drained(drained);

    controller.tick(Some(&snapshot(Some(20.0), Some(20.0))));

    for id in HeaterId::ALL {
        assert!(!outputs.pin(id));
        let status = service.status().get(id);
        assert_eq!(status.mode, HeaterMode::ManualOn);
        assert_eq!(status.fault, Some(HeaterFault::SystemDrained));
    }
}

#[tokio::test(start_paused = true)]
async fn heater_resumes_after_drained_cleared() {
    let drained = DrainedFeed::default();
    drained.set(true);
    let outputs = FakeOutputs::default();
    let service = shared_service();
    let mut controller = HeaterController::new(outputs.clone(), Arc::clone(&service))
        .with_drained(drained.clone());
    let cold = snapshot(Some(20.0), Some(20.0));

    controller.tick(Some(&cold));
    assert!(!outputs.pin(HeaterId::Tank));

    drained.set(false);
    controller.tick(Some(&cold));

    for id in HeaterId::ALL {
        assert!(outputs.pin(id));
        assert_eq!(service.status().get(id).fault, None);
    }
}
