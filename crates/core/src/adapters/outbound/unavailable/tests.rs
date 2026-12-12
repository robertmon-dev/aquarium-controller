use super::{UnavailablePumpStore, UnavailableReservoirStore};
use crate::application::pump::stored_flood_latch;
use crate::application::{PumpService, ReservoirService, ReservoirTiming};
use crate::domain::cron::CivilTime;
use crate::domain::pump::{ChannelMode, OverrideError, PumpId, PumpSettings};
use crate::domain::reservoir::{ReservoirSettings, ReservoirSettingsPatch};
use crate::ports::inbound::{PumpControl, ReservoirControl, ReservoirSettingsError};
use crate::ports::outbound::{Clock, PumpStatusSource};

struct Synced;

impl Clock for Synced {
    fn epoch_seconds(&self) -> Option<u64> {
        Some(1_700_000_000)
    }

    fn uptime_seconds(&self) -> u64 {
        10
    }

    fn local_minute_of_day(&self) -> Option<u16> {
        None
    }

    fn local_month(&self) -> Option<u8> {
        None
    }

    fn local_civil_time(&self) -> Option<CivilTime> {
        None
    }
}

fn service() -> PumpService<UnavailablePumpStore, Synced> {
    PumpService::new(
        PumpSettings::DEFAULT,
        UnavailablePumpStore {
            flood_enabled: false,
        },
        Synced,
        None,
    )
}

#[tokio::test(start_paused = true)]
async fn a_pump_override_is_refused_without_nvs_and_the_pump_is_not_reported_off() {
    for (id, duration_s) in [(PumpId::Return, Some(600)), (PumpId::Uv, None)] {
        let service = service();

        let refused = service.set_override(id, duration_s);

        assert!(
            matches!(refused, Err(OverrideError::NotPersisted(_))),
            "{id:?}: {refused:?}"
        );
        assert_eq!(service.status().channels.get(id).mode, ChannelMode::Auto);
    }
}

#[tokio::test(start_paused = true)]
async fn no_return_hold_is_reported_without_nvs() {
    let service = service();
    service.persist_pending();

    assert!(!service.status().return_held_after_drain);
    assert!(!service.pump_telemetry().return_held_after_drain);
}

#[test]
fn the_flood_lockout_stays_latched_without_nvs_only_when_flood_runs() {
    assert!(stored_flood_latch(&UnavailablePumpStore {
        flood_enabled: true
    }));
    assert!(!stored_flood_latch(&UnavailablePumpStore {
        flood_enabled: false
    }));
}

fn barrel() -> ReservoirService<UnavailableReservoirStore, Synced> {
    ReservoirService::new(
        ReservoirSettings::DEFAULT,
        UnavailableReservoirStore,
        Synced,
        None,
        ReservoirTiming::DEFAULT,
    )
}

#[test]
fn the_barrel_starts_clean_without_nvs() {
    let service = barrel();

    let status = service.status();

    assert_eq!(status.fault, None);
    assert!(!status.held_after_reboot);
    assert!(!status.auto_latched);
    assert!(service.storage_faults().is_empty());
    assert_eq!(service.clear_fault(), Ok(()));
}

#[test]
fn a_barrel_patch_without_nvs_is_not_stored() {
    let service = barrel();

    let refused = service.apply_settings(ReservoirSettingsPatch {
        refill_debounce_s: Some(900),
        ..Default::default()
    });

    assert!(matches!(
        refused,
        Err(ReservoirSettingsError::NotPersisted(_))
    ));
    assert_eq!(service.settings(), ReservoirSettings::DEFAULT);
}

#[test]
fn degraded_mode_keeps_the_system_not_drained() {
    let service = service();

    assert!(!service.system_drained());
    let faults = service.storage_faults();
    assert_eq!(faults.len(), 1);
    assert_eq!(faults[0].record, "pump_op");
}
