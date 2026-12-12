use std::sync::Mutex;

use super::*;
use crate::adapters::outbound::memory::VolatileCalibrationStore;
use crate::domain::calibration::PhCalibration;
use crate::ports::outbound::RecordError;

const PH: PhCalibration = PhCalibration {
    neutral_volts: 1.500,
    acid_volts: 1.67748,
    calibrated_at_celsius: 25.0,
};

fn defaults() -> Calibration {
    Calibration {
        ph: PH,
        makeup_tank_celsius: 25.0,
        tds_factor: 1.0,
    }
}

#[derive(Default)]
struct FakeStore {
    loaded: Option<Calibration>,
    written: Mutex<Vec<Calibration>>,
    fails: bool,
}

impl FakeStore {
    fn empty() -> Self {
        Self::default()
    }

    fn holding(value: Calibration) -> Self {
        Self {
            loaded: Some(value),
            ..Self::default()
        }
    }

    fn failing() -> Self {
        Self {
            fails: true,
            ..Self::default()
        }
    }

    fn writes(&self) -> Vec<Calibration> {
        self.written.lock().expect("not poisoned").clone()
    }
}

impl CalibrationPersistence for &FakeStore {
    fn load(&self) -> Result<Option<ActiveCalibration>, RecordError> {
        Ok(self.loaded.map(ActiveCalibration::trusted))
    }

    fn store(&self, calibration: &ActiveCalibration) -> Result<(), &'static str> {
        if self.fails {
            return Err("fake: the flash is worn out");
        }

        self.written
            .lock()
            .expect("not poisoned")
            .push(calibration.value);
        Ok(())
    }
}

fn patch_temperature(celsius: f32) -> CalibrationPatch {
    CalibrationPatch {
        ph: None,
        makeup_tank_celsius: Some(celsius),
        tds_factor: None,
    }
}

#[test]
fn an_empty_store_falls_back_to_the_defaults() {
    let store = FakeStore::empty();
    let service = CalibrationService::new(defaults(), &store);

    assert_eq!(service.current(), defaults());
    assert_eq!(
        service.calibration(),
        ActiveCalibration::trusted(defaults())
    );
}

#[test]
fn a_stored_calibration_wins_over_the_defaults() {
    let mut stored = defaults();
    stored.makeup_tank_celsius = 19.0;
    stored.tds_factor = 1.35;

    let store = FakeStore::holding(stored);
    let service = CalibrationService::new(defaults(), &store);

    assert_eq!(service.current(), stored);
}

#[test]
fn applying_a_patch_updates_the_reading_and_writes_it_through() {
    let store = FakeStore::empty();
    let service = CalibrationService::new(defaults(), &store);

    let applied = service
        .apply(patch_temperature(23.0))
        .expect("a sane temperature is accepted");

    assert_eq!(applied.makeup_tank_celsius, 23.0);
    assert_eq!(service.current().makeup_tank_celsius, 23.0);
    assert_eq!(store.writes().len(), 1);
    assert_eq!(store.writes()[0].makeup_tank_celsius, 23.0);
}

#[test]
fn an_invalid_patch_is_rejected_without_touching_the_store() {
    let store = FakeStore::empty();
    let service = CalibrationService::new(defaults(), &store);

    let rejected = service.apply(patch_temperature(80.0));

    assert!(matches!(rejected, Err(CalibrationError::Invalid(_))));
    assert_eq!(service.current(), defaults());
    assert!(store.writes().is_empty());
}

#[test]
fn a_failed_write_leaves_the_calibration_unchanged() {
    let store = FakeStore::failing();
    let service = CalibrationService::new(defaults(), &store);

    let rejected = service.apply(patch_temperature(23.0));

    assert!(matches!(rejected, Err(CalibrationError::NotPersisted(_))));
    assert_eq!(
        service.current(),
        defaults(),
        "a calibration that cannot survive a reboot must not be applied"
    );
}

#[test]
fn a_patch_replacing_the_ph_points_is_validated_as_a_whole() {
    let store = FakeStore::empty();
    let service = CalibrationService::new(defaults(), &store);

    let dead = CalibrationPatch {
        ph: Some(PhCalibration {
            neutral_volts: 1.5,
            acid_volts: 1.5,
            calibrated_at_celsius: 25.0,
        }),
        makeup_tank_celsius: None,
        tds_factor: None,
    };

    assert!(matches!(
        service.apply(dead),
        Err(CalibrationError::Invalid(_))
    ));
}

#[test]
fn the_service_reads_back_as_a_calibration_source() {
    let store = FakeStore::empty();
    let service = CalibrationService::new(defaults(), &store);

    service.apply(patch_temperature(21.0)).expect("accepted");

    assert_eq!(service.calibration().value.makeup_tank_celsius, 21.0);
}

#[test]
fn calibration_changes_wait_for_readback_and_preserve_untouched_fields() {
    let store = Arc::new(VolatileCalibrationStore::default());
    let saved = Calibration {
        tds_factor: 1.35,
        ..defaults()
    };
    store.put(saved);
    store.fail_reads(true);
    let service = CalibrationService::new(defaults(), Arc::clone(&store));
    let active = service.calibration();
    assert!(!active.ph_trusted && !active.tds_trusted);
    assert_eq!(service.storage_faults()[0].fault, RecordFault::Unreadable);
    assert!(matches!(
        service.apply(patch_temperature(23.0)),
        Err(CalibrationError::NotPersisted(_))
    ));
    assert_eq!(store.stored(), Some(saved));
    store.fail_reads(false);
    service.apply(patch_temperature(23.0)).unwrap();
    assert_eq!(
        store.stored(),
        Some(Calibration {
            makeup_tank_celsius: 23.0,
            ..saved
        })
    );
    assert!(service.storage_faults().is_empty());
    assert_eq!(
        service.calibration(),
        ActiveCalibration::trusted(service.current())
    );
}

#[test]
fn a_partial_repair_only_trusts_the_written_probe_even_after_reboot() {
    let store = Arc::new(VolatileCalibrationStore::default());
    store.put(Calibration {
        tds_factor: -1.0,
        ..defaults()
    });
    let service = CalibrationService::new(defaults(), Arc::clone(&store));
    let active = service.calibration();
    assert!(!active.ph_trusted && !active.tds_trusted);
    assert_eq!(service.storage_faults()[0].fault, RecordFault::Damaged);

    service.apply(patch_temperature(22.0)).unwrap();
    let active = service.calibration();
    assert!(!active.ph_trusted && !active.tds_trusted);

    let tds = CalibrationPatch {
        tds_factor: Some(0.55),
        ..patch_temperature(22.0)
    };
    store.fail_writes(true);
    assert!(matches!(
        service.apply(tds),
        Err(CalibrationError::NotPersisted(_))
    ));
    assert!(!service.calibration().tds_trusted);
    store.fail_writes(false);
    service.apply(tds).unwrap();

    let rebooted = CalibrationService::new(defaults(), store);
    let active = rebooted.calibration();
    assert!(!active.ph_trusted && active.tds_trusted);
    assert_eq!(rebooted.storage_faults()[0].fault, RecordFault::Damaged);

    rebooted
        .apply(CalibrationPatch {
            ph: Some(PH),
            makeup_tank_celsius: None,
            tds_factor: None,
        })
        .unwrap();
    assert_eq!(
        rebooted.calibration(),
        ActiveCalibration::trusted(rebooted.current())
    );
    assert!(rebooted.storage_faults().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_calibration_is_read_back_while_running() {
    let store = Arc::new(VolatileCalibrationStore::default());
    let saved = Calibration {
        tds_factor: 1.35,
        ..defaults()
    };
    store.put(saved);
    store.fail_reads(true);
    let service = CalibrationService::new(defaults(), Arc::clone(&store));
    assert!(!service.calibration().ph_trusted);
    store.fail_reads(false);

    tokio::time::advance(std::time::Duration::from_secs(10)).await;

    assert_eq!(service.calibration(), ActiveCalibration::trusted(saved));
    assert!(service.storage_faults().is_empty());
}

#[test]
fn calibration_is_refused_while_drained_and_accepted_once_it_clears() {
    let store = FakeStore::empty();
    let drained = DrainedFeed::default();
    let service = CalibrationService::new(defaults(), &store).with_drained(drained.clone());

    drained.set(true);
    assert_eq!(
        service.apply(patch_temperature(23.0)),
        Err(CalibrationError::SystemDrained)
    );
    assert!(store.writes().is_empty());
    assert_eq!(service.current(), defaults());

    drained.set(false);
    assert!(service.apply(patch_temperature(23.0)).is_ok());
}
