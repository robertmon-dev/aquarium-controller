use std::sync::Arc;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::*;
use crate::domain::pump::{ChannelMode, PumpId, PumpSettings, PumpSettingsPatch, RuntimeCounters};
use crate::ports::inbound::{PumpControl, PumpSettingsError};
use crate::ports::outbound::PumpRecord;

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
