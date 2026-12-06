use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::LocalSet;
use tokio::time::timeout;

use super::{lighting_loop, LightingService};
use crate::adapters::outbound::memory::VolatileLightingStore;
use crate::application::supervision::{BeatProbe, Heartbeat};
use crate::domain::cron::CivilTime;
use crate::domain::lighting::{
    ChannelLevels, LightingPalette, LightingPalettePatch, LightingTarget,
};
use crate::domain::metrics::LightingProfile;
use crate::domain::storage::{RecordFault, StorageFault};
use crate::domain::supervision::LoopName;
use crate::ports::inbound::{LightingControl, LightingOverrideError, LightingPaletteError};
use crate::ports::outbound::{
    Clock, LightingOutputs, LightingPersistence, LightingStatusSource, RecordError,
};
use crate::protocol::settings_record::LIGHTING_RECORD_KEY;

struct NoonInJune;

impl Clock for NoonInJune {
    fn epoch_seconds(&self) -> Option<u64> {
        Some(1_750_000_000)
    }

    fn uptime_seconds(&self) -> u64 {
        0
    }

    fn local_minute_of_day(&self) -> Option<u16> {
        Some(12 * 60)
    }

    fn local_month(&self) -> Option<u8> {
        Some(6)
    }

    fn local_civil_time(&self) -> Option<CivilTime> {
        None
    }
}

#[derive(Clone, Default)]
struct RecordingOutputs {
    written: Arc<Mutex<Vec<ChannelLevels>>>,
    pins: Arc<Mutex<ChannelLevels>>,
    failing: Arc<Mutex<bool>>,
}

impl RecordingOutputs {
    fn written(&self) -> Vec<ChannelLevels> {
        self.written.lock().unwrap().clone()
    }

    fn fail(&self, failing: bool) {
        *self.failing.lock().unwrap() = failing;
    }
}

impl LightingOutputs for RecordingOutputs {
    fn set_levels(&mut self, levels: ChannelLevels) -> Result<(), &'static str> {
        let mut pins = self.pins.lock().unwrap();
        pins.red_pct = levels.red_pct;
        if *self.failing.lock().unwrap() {
            return Err("green channel refused");
        }
        *pins = levels;
        self.written.lock().unwrap().push(levels);
        Ok(())
    }
}

struct RefusingStore;

impl LightingPersistence for RefusingStore {
    fn load(&self) -> Result<Option<LightingPalette>, RecordError> {
        Ok(None)
    }

    fn store(&self, _value: &LightingPalette) -> Result<(), &'static str> {
        Err("flash is full")
    }
}

fn service() -> Arc<LightingService<VolatileLightingStore>> {
    Arc::new(LightingService::new(
        LightingPalette::DEFAULT,
        VolatileLightingStore::default(),
    ))
}

const MOON: ChannelLevels = ChannelLevels::new(1, 2, 3, 4);

#[test]
fn a_stored_palette_wins_over_the_defaults() {
    let store = VolatileLightingStore::default();
    let stored = LightingPalette {
        moonlight: MOON,
        ..LightingPalette::DEFAULT
    };
    store.store(&stored).unwrap();

    let service = LightingService::new(LightingPalette::DEFAULT, store);
    assert_eq!(service.palette(), stored);
}

#[test]
fn an_invalid_stored_palette_falls_back_to_the_defaults() {
    let store = VolatileLightingStore::default();
    let mut stored = LightingPalette::DEFAULT;
    stored.sunset.red_pct = 200;
    store.store(&stored).unwrap();

    let service = LightingService::new(LightingPalette::DEFAULT, store);
    assert_eq!(service.palette(), LightingPalette::DEFAULT);
}

#[test]
fn a_valid_patch_is_stored_and_applied() {
    let service = service();
    let patch = LightingPalettePatch {
        moonlight: Some(MOON),
        ..LightingPalettePatch::default()
    };

    let applied = service.apply_palette(patch).expect("accepted");
    assert_eq!(applied.moonlight, MOON);
    assert_eq!(service.palette().moonlight, MOON);
}

#[test]
fn an_out_of_range_patch_is_rejected_and_changes_nothing() {
    let service = service();
    let patch = LightingPalettePatch {
        daylight: Some(ChannelLevels::new(0, 0, 0, 101)),
        ..LightingPalettePatch::default()
    };

    assert!(matches!(
        service.apply_palette(patch),
        Err(LightingPaletteError::Invalid(_))
    ));
    assert_eq!(service.palette(), LightingPalette::DEFAULT);
}

#[test]
fn a_patch_that_cannot_be_stored_changes_nothing() {
    let service = LightingService::new(LightingPalette::DEFAULT, RefusingStore);
    let patch = LightingPalettePatch {
        moonlight: Some(MOON),
        ..LightingPalettePatch::default()
    };

    assert!(matches!(
        service.apply_palette(patch),
        Err(LightingPaletteError::NotPersisted(_))
    ));
    assert_eq!(service.palette(), LightingPalette::DEFAULT);
}

#[test]
fn status_is_unavailable_until_something_is_published() {
    assert!(!service().lighting_status().available);
}

#[tokio::test(start_paused = true)]
async fn a_timed_override_expires() {
    let service = service();
    service
        .set_override(LightingTarget::Profile(LightingProfile::Off), Some(10))
        .unwrap();
    assert!(service.current_override().is_some());

    tokio::time::sleep(Duration::from_secs(11)).await;
    assert!(service.current_override().is_none());
}

#[tokio::test(start_paused = true)]
async fn the_remaining_override_time_rounds_up() {
    let service = service();
    service
        .set_override(LightingTarget::Profile(LightingProfile::Off), Some(10))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(500)).await;

    assert_eq!(
        service
            .current_override()
            .and_then(|over| over.expires_in_s),
        Some(10)
    );
}

#[tokio::test(start_paused = true)]
async fn the_override_expiry_is_the_stored_deadline() {
    let service = service();
    assert_eq!(service.override_expiry(), None);

    let set_at = tokio::time::Instant::now();
    service
        .set_override(LightingTarget::Profile(LightingProfile::Off), Some(10))
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        service.override_expiry(),
        Some(set_at + Duration::from_secs(10))
    );

    tokio::time::sleep(Duration::from_millis(9_500)).await;
    assert_eq!(service.override_expiry(), None);
}

#[tokio::test(start_paused = true)]
async fn an_override_without_a_duration_has_no_expiry() {
    let service = service();
    service
        .set_override(LightingTarget::Profile(LightingProfile::Off), None)
        .unwrap();

    assert_eq!(service.override_expiry(), None);
}

async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

fn spawn(
    service: &Arc<LightingService<VolatileLightingStore>>,
    outputs: &RecordingOutputs,
    republish: &Arc<Notify>,
) {
    spawn_beating(
        service,
        outputs,
        republish,
        BeatProbe::heartbeat(LoopName::Lighting).0,
    );
}

fn spawn_beating(
    service: &Arc<LightingService<VolatileLightingStore>>,
    outputs: &RecordingOutputs,
    republish: &Arc<Notify>,
    heartbeat: Heartbeat,
) {
    tokio::task::spawn_local(lighting_loop(
        NoonInJune,
        Arc::clone(service),
        outputs.clone(),
        Arc::clone(republish),
        Duration::from_secs(30),
        heartbeat,
    ));
}

#[tokio::test(start_paused = true)]
async fn the_loop_beats_every_pass() {
    LocalSet::new()
        .run_until(async {
            let (heartbeat, probe) = BeatProbe::heartbeat(LoopName::Lighting);
            spawn_beating(
                &service(),
                &RecordingOutputs::default(),
                &Arc::new(Notify::new()),
                heartbeat,
            );

            tokio::time::sleep(Duration::from_secs(95)).await;

            assert!(probe.count() >= 4, "beats: {}", probe.count());
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn the_loop_applies_the_schedule_and_publishes_it() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            let republish = Arc::new(Notify::new());
            spawn(&service, &outputs, &republish);
            settle().await;

            assert_eq!(outputs.written(), vec![LightingPalette::DEFAULT.daylight]);
            let status = service.lighting_status();
            assert!(status.available);
            assert_eq!(status.profile, LightingProfile::Daylight);
            assert_eq!(status.channels, LightingPalette::DEFAULT.daylight);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn unchanged_levels_are_not_rewritten_on_the_next_tick() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;

            tokio::time::sleep(Duration::from_secs(31)).await;
            settle().await;

            assert_eq!(outputs.written().len(), 1);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn an_override_is_applied_without_waiting_for_the_tick() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;

            service
                .set_override(LightingTarget::Channels(MOON), None)
                .unwrap();
            settle().await;

            assert_eq!(outputs.written().last(), Some(&MOON));
            assert!(service.lighting_status().override_active);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_palette_change_is_applied_without_waiting_for_the_tick() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;

            service
                .apply_palette(LightingPalettePatch {
                    daylight: Some(MOON),
                    ..LightingPalettePatch::default()
                })
                .unwrap();
            settle().await;

            assert_eq!(outputs.written().last(), Some(&MOON));
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_timed_override_ends_on_time() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;

            service
                .set_override(LightingTarget::Channels(MOON), Some(5))
                .unwrap();
            settle().await;
            tokio::time::sleep(Duration::from_secs(5)).await;
            settle().await;

            assert_eq!(
                outputs.written().last(),
                Some(&LightingPalette::DEFAULT.daylight)
            );
            assert!(!service.lighting_status().override_active);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_timed_override_ends_on_time_after_a_mid_second_wake() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;

            service
                .set_override(LightingTarget::Channels(MOON), Some(5))
                .unwrap();
            settle().await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            service
                .apply_palette(LightingPalettePatch {
                    moonlight: Some(MOON),
                    ..LightingPalettePatch::default()
                })
                .unwrap();
            settle().await;
            tokio::time::sleep(Duration::from_millis(4_500)).await;
            settle().await;

            assert_eq!(
                outputs.written().last(),
                Some(&LightingPalette::DEFAULT.daylight)
            );
            assert!(!service.lighting_status().override_active);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_refused_write_is_retried_and_not_published() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            outputs.fail(true);
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;

            assert!(!service.lighting_status().available);

            outputs.fail(false);
            tokio::time::sleep(Duration::from_secs(31)).await;
            settle().await;

            assert_eq!(outputs.written(), vec![LightingPalette::DEFAULT.daylight]);
            assert!(service.lighting_status().available);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn the_first_apply_asks_for_a_republish() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            let republish = Arc::new(Notify::new());
            spawn(&service, &outputs, &republish);
            settle().await;

            assert!(timeout(Duration::from_millis(1), republish.notified())
                .await
                .is_ok());
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_tick_does_not_ask_for_a_republish() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            let republish = Arc::new(Notify::new());
            spawn(&service, &outputs, &republish);
            settle().await;
            timeout(Duration::from_millis(1), republish.notified())
                .await
                .expect("first apply notifies");

            tokio::time::sleep(Duration::from_secs(31)).await;
            settle().await;

            assert!(timeout(Duration::from_millis(1), republish.notified())
                .await
                .is_err());
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn clearing_an_override_restores_the_schedule_without_waiting_for_the_tick() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;
            service
                .set_override(LightingTarget::Channels(MOON), None)
                .unwrap();
            settle().await;
            assert_eq!(outputs.written().last(), Some(&MOON));

            service.clear_override();
            settle().await;

            assert_eq!(
                outputs.written().last(),
                Some(&LightingPalette::DEFAULT.daylight)
            );
            let status = service.lighting_status();
            assert!(!status.override_active);
            assert_eq!(status.profile, LightingProfile::Daylight);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn clearing_an_override_after_a_partial_write_restores_all_channels() {
    LocalSet::new()
        .run_until(async {
            let service = service();
            let outputs = RecordingOutputs::default();
            spawn(&service, &outputs, &Arc::new(Notify::new()));
            settle().await;
            let published = service.lighting_status();

            outputs.fail(true);
            service
                .set_override(LightingTarget::Channels(MOON), None)
                .unwrap();
            settle().await;

            assert_eq!(service.lighting_status(), published);
            assert_eq!(outputs.pins.lock().unwrap().red_pct, MOON.red_pct);

            outputs.fail(false);
            service.clear_override();
            settle().await;
            assert_eq!(*outputs.pins.lock().unwrap(), published.channels);
        })
        .await;
}

const FORTY: ChannelLevels = ChannelLevels::new(40, 40, 40, 40);

fn stored_palette() -> LightingPalette {
    LightingPalette {
        daylight: FORTY,
        ..LightingPalette::DEFAULT
    }
}

fn sunrise_patch(levels: ChannelLevels) -> LightingPalettePatch {
    LightingPalettePatch {
        sunrise: Some(levels),
        ..Default::default()
    }
}

fn service_on(store: &Arc<VolatileLightingStore>) -> LightingService<Arc<VolatileLightingStore>> {
    LightingService::new(LightingPalette::DEFAULT, Arc::clone(store))
}

#[test]
fn an_unreadable_palette_refuses_a_patch_and_keeps_the_record() {
    let store = Arc::new(VolatileLightingStore::default());
    store.put(stored_palette());
    store.fail_reads(true);
    let service = service_on(&store);

    assert_eq!(service.palette(), LightingPalette::DEFAULT);
    assert!(matches!(
        service.apply_palette(sunrise_patch(MOON)),
        Err(LightingPaletteError::NotPersisted(_))
    ));
    assert_eq!(service.palette(), LightingPalette::DEFAULT);
    assert_eq!(store.stored(), Some(stored_palette()));
}

#[test]
fn a_palette_patch_after_recovery_keeps_the_stored_channels() {
    let store = Arc::new(VolatileLightingStore::default());
    store.put(stored_palette());
    store.fail_reads(true);
    let service = service_on(&store);
    store.fail_reads(false);

    let applied = service.apply_palette(sunrise_patch(MOON)).unwrap();

    assert_eq!(applied.daylight, FORTY);
    assert_eq!(applied.sunrise, MOON);
    assert_eq!(store.stored(), Some(applied));
}

#[test]
fn a_damaged_palette_is_replaced_by_the_next_patch() {
    let store = Arc::new(VolatileLightingStore::default());
    store.put(stored_palette());
    store.damage(true);
    let service = service_on(&store);

    let applied = service.apply_palette(sunrise_patch(MOON)).unwrap();

    assert_eq!(
        applied,
        LightingPalette {
            sunrise: MOON,
            ..LightingPalette::DEFAULT
        }
    );
    assert_eq!(store.stored(), Some(applied));
}

#[test]
fn lighting_storage_faults_follow_the_palette_record() {
    let store = Arc::new(VolatileLightingStore::default());
    store.fail_reads(true);
    let service = service_on(&store);

    assert_eq!(
        service.storage_faults(),
        vec![StorageFault {
            record: LIGHTING_RECORD_KEY,
            fault: RecordFault::Unreadable,
        }]
    );

    store.fail_reads(false);
    service.apply_palette(sunrise_patch(MOON)).unwrap();
    assert!(service.storage_faults().is_empty());
}

#[test]
fn an_invalid_palette_patch_on_an_unreadable_record_is_reported_as_invalid() {
    let store = Arc::new(VolatileLightingStore::default());
    store.fail_reads(true);
    let service = service_on(&store);

    assert!(matches!(
        service.apply_palette(sunrise_patch(ChannelLevels::new(101, 0, 0, 0))),
        Err(LightingPaletteError::Invalid(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_palette_is_read_back_while_running() {
    let store = Arc::new(VolatileLightingStore::default());
    store.put(stored_palette());
    store.fail_reads(true);
    let service = service_on(&store);
    assert_eq!(service.palette(), LightingPalette::DEFAULT);
    store.fail_reads(false);

    tokio::time::advance(Duration::from_secs(10)).await;

    assert_eq!(service.palette(), stored_palette());
    assert!(service.storage_faults().is_empty());
}

#[test]
fn an_override_is_refused_while_lighting_control_is_not_running() {
    let store = Arc::new(VolatileLightingStore::default());
    let service = service_on(&store).with_control_running(false);

    let refused = service.set_override(LightingTarget::Profile(LightingProfile::Daylight), None);

    assert_eq!(refused, Err(LightingOverrideError::ControlStopped));
    assert_eq!(service.current_override(), None);
}
