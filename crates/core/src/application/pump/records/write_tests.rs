use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::*;
use crate::application::pump::{PumpController, PumpService};
use crate::domain::pump::{ChannelMode, PumpId, PumpSettings, PumpSettingsPatch, RuntimeCounters};
use crate::ports::inbound::{PumpControl, PumpSettingsError};
use crate::ports::outbound::{PumpRecord, PumpStore, RecordError};

const NONE_STORED: &[u8] = br#"[null,null]"#;

fn unreadable(record: PumpRecord, bytes: &[u8]) -> Arc<VolatilePumpStore> {
    let store = Arc::new(VolatilePumpStore::default());
    store.put(record, bytes.to_vec());
    store.fail_reads(record, true);
    store
}

#[tokio::test(start_paused = true)]
async fn a_settings_patch_is_refused_while_the_record_stays_unreadable() {
    let stored = serde_json::to_vec(&PumpSettings::DEFAULT).unwrap();
    let store = unreadable(PumpRecord::Settings, &stored);
    let service = service_on(&store, TestClock::synced(EPOCH));

    assert!(matches!(
        service.apply_settings(PumpSettingsPatch::default()),
        Err(PumpSettingsError::NotPersisted(_))
    ));
    assert_eq!(store.get(PumpRecord::Settings), Some(stored));
}

#[tokio::test(start_paused = true)]
async fn an_override_works_at_once_while_its_record_is_unreadable() {
    let store = unreadable(PumpRecord::Overrides, NONE_STORED);
    let service = service_on(&store, TestClock::synced(EPOCH));

    let status = service
        .set_override(PumpId::Return, Some(600))
        .expect("applied");
    service.persist_pending();

    assert_eq!(status.mode, ChannelMode::ManualOff);
    assert_eq!(store.get(PumpRecord::Overrides), Some(NONE_STORED.to_vec()));
}

#[tokio::test(start_paused = true)]
async fn an_override_can_be_cleared_while_its_record_is_unreadable() {
    let store = unreadable(PumpRecord::Overrides, NONE_STORED);
    let service = service_on(&store, TestClock::synced(EPOCH));
    service
        .set_override(PumpId::Return, Some(600))
        .expect("applied");

    service.clear_override(PumpId::Return).expect("cleared");

    assert_eq!(
        service.status().channels.get(PumpId::Return).mode,
        ChannelMode::Auto
    );
}

#[tokio::test(start_paused = true)]
async fn runtime_is_not_flushed_over_an_unreadable_record() {
    let stored = serde_json::to_vec(&RuntimeCounters {
        runtime_s: [100, 0, 0, 0],
        reset_at: [None; 4],
    })
    .unwrap();
    let store = unreadable(PumpRecord::Runtime, &stored);
    let service = service_on(&store, TestClock::synced(EPOCH));

    service.flush_runtime();
    service.reset_runtime(PumpId::Uv);

    assert_eq!(store.get(PumpRecord::Runtime), Some(stored));
}

#[derive(Default)]
struct RefusingOverrides {
    inner: VolatilePumpStore,
    refuse: AtomicBool,
}

impl PumpStore for RefusingOverrides {
    fn load(&self, record: PumpRecord) -> Result<Option<Vec<u8>>, RecordError> {
        self.inner.load(record)
    }

    fn store(&self, record: PumpRecord, bytes: &[u8]) -> Result<(), &'static str> {
        if record == PumpRecord::Overrides && self.refuse.load(Ordering::Relaxed) {
            return Err("flash is full");
        }

        self.inner.store(record, bytes)
    }

    fn erase(&self, record: PumpRecord) -> Result<(), &'static str> {
        self.inner.erase(record)
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_override_write_is_retried_without_reporting_a_change() {
    let store = Arc::new(RefusingOverrides::default());
    let clock = TestClock::synced(EPOCH);
    let service = Arc::new(PumpService::new(
        PumpSettings::DEFAULT,
        Arc::clone(&store),
        Arc::clone(&clock),
        None,
    ));
    let mut controller =
        PumpController::new(RecordingOutputs::default(), Arc::clone(&service), timing());
    service.set_override(PumpId::Uv, Some(60)).expect("stored");
    controller.tick(None, Instant::now());
    store.refuse.store(true, Ordering::Relaxed);
    tokio::time::advance(Duration::from_secs(61)).await;
    clock.advance(61);
    assert!(
        controller.tick(None, Instant::now()),
        "the override expired"
    );

    for pass in 0..5 {
        tokio::time::advance(Duration::from_secs(1)).await;
        clock.advance(1);
        assert!(!controller.tick(None, Instant::now()), "pass {pass}");
    }

    store.refuse.store(false, Ordering::Relaxed);
    tokio::time::advance(Duration::from_secs(1)).await;
    controller.tick(None, Instant::now());
    assert_eq!(
        store.inner.get(PumpRecord::Overrides),
        Some(NONE_STORED.to_vec())
    );
}

#[tokio::test(start_paused = true)]
async fn an_override_waiting_for_its_record_does_not_report_a_change_on_every_pass() {
    let store = unreadable(PumpRecord::Overrides, NONE_STORED);
    let mut rig = Rig::build(Arc::clone(&store), TestClock::synced(EPOCH), None);
    rig.tick(None);
    rig.set_override(PumpId::Uv, None);
    rig.tick(None);

    for pass in 0..5 {
        rig.now += Duration::from_secs(1);
        assert!(!rig.tick(None), "pass {pass}");
    }
}
