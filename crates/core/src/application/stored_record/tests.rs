use super::{RecordStatus, StoredRecord};
use crate::domain::storage::RecordFault;
use crate::ports::outbound::RecordError;

const UNREADABLE: RecordError = RecordError::Unreadable("read failed");
const DAMAGED: RecordError = RecordError::Damaged("damaged");

fn keep_stored(_: &u8, stored: u8) -> u8 {
    stored
}

#[test]
fn a_stored_value_is_saved() {
    let record = StoredRecord::restore(Ok(Some(7_u8)), 1, 2);

    assert_eq!(*record, 7);
    assert!(!record.unsaved());
    assert_eq!(record.fault(), None);
    assert_eq!(record.status(), RecordStatus::Stored);
}

#[test]
fn an_absent_record_starts_on_the_absent_value_and_counts_as_saved() {
    let record = StoredRecord::restore(Ok(None), 1_u8, 2);

    assert_eq!(*record, 1);
    assert!(!record.unsaved());
    assert_eq!(record.fault(), None);
}

#[test]
fn an_unreadable_record_starts_on_the_fallback() {
    let record = StoredRecord::restore(Err(UNREADABLE), 1_u8, 2);

    assert_eq!(*record, 2);
    assert!(record.unsaved());
    assert_eq!(record.fault(), Some(RecordFault::Unreadable));
    assert_eq!(record.status(), RecordStatus::Unread);
}

#[test]
fn a_damaged_record_starts_on_the_fallback() {
    let record = StoredRecord::restore(Err(DAMAGED), 1_u8, 2);

    assert_eq!(*record, 2);
    assert_eq!(record.fault(), Some(RecordFault::Damaged));
    assert_eq!(record.status(), RecordStatus::Damaged);
}

#[test]
fn a_write_is_refused_while_the_record_stays_unreadable() {
    let mut record = StoredRecord::restore(Err(UNREADABLE), 1_u8, 2);
    let mut stored = None;

    let written: Result<(), &str> = record.write_back(
        || Err(UNREADABLE),
        keep_stored,
        |value| {
            stored = Some(*value);
            Ok(())
        },
        |value| value + 10,
    );

    assert_eq!(written, Err("read failed"));
    assert_eq!(stored, None);
    assert_eq!(*record, 2);
}

#[test]
fn a_write_after_recovery_applies_the_change_to_the_stored_value() {
    let mut record = StoredRecord::restore(Err(UNREADABLE), 1_u8, 2);
    let mut stored = None;

    record
        .write_back::<&str>(
            || Ok(Some(5)),
            keep_stored,
            |value| {
                stored = Some(*value);
                Ok(())
            },
            |value| value + 10,
        )
        .unwrap();

    assert_eq!(stored, Some(15));
    assert_eq!(*record, 15);
    assert!(!record.unsaved());
    assert_eq!(record.fault(), None);
}

#[test]
fn a_recovered_absent_record_merges_the_absent_value() {
    let mut record = StoredRecord::restore(Err(UNREADABLE), 1_u8, 2);

    record
        .read_back(|| Ok(None), |current, stored| current + stored)
        .unwrap();

    assert_eq!(*record, 3);
    assert!(record.unsaved());
    assert_eq!(record.fault(), None);
}

#[test]
fn a_damaged_record_is_overwritten_without_reading_it_again() {
    let mut record = StoredRecord::restore(Err(DAMAGED), 1_u8, 2);
    let mut reads = 0;

    record
        .write_back::<&str>(
            || {
                reads += 1;
                Err(UNREADABLE)
            },
            keep_stored,
            |_| Ok(()),
            |value| value + 1,
        )
        .unwrap();

    assert_eq!(reads, 0);
    assert_eq!(*record, 3);
    assert_eq!(record.fault(), None);
}

#[test]
fn a_record_found_damaged_on_read_back_can_be_overwritten() {
    let mut record = StoredRecord::restore(Err(UNREADABLE), 1_u8, 2);

    record
        .write_back::<&str>(|| Err(DAMAGED), keep_stored, |_| Ok(()), |value| value + 1)
        .unwrap();

    assert_eq!(*record, 3);
    assert_eq!(record.fault(), None);
}

#[test]
fn a_failed_store_leaves_ram_and_state_unchanged() {
    let mut record = StoredRecord::restore(Ok(Some(4_u8)), 1, 2);

    let written: Result<(), &str> = record.write_back(
        || Ok(Some(4)),
        keep_stored,
        |_| Err("full"),
        |value| value + 1,
    );

    assert_eq!(written, Err("full"));
    assert_eq!(*record, 4);
    assert!(!record.unsaved());
}

#[test]
fn a_ram_change_is_unsaved_until_written() {
    let mut record = StoredRecord::restore(Ok(Some(4_u8)), 1, 2);

    record.set(9);

    assert!(record.unsaved());
    assert_eq!(record.fault(), None);
}

fn below_ten(value: &u8) -> Result<(), &'static str> {
    if *value < 10 {
        Ok(())
    } else {
        Err("too large")
    }
}

#[test]
fn a_patch_reports_an_invalid_value_before_the_failed_read() {
    let mut record = StoredRecord::restore(Err(UNREADABLE), 1_u8, 2);

    let invalid: Result<(), &str> = record.patch(|| Err(UNREADABLE), |_| 20, below_ten, |_| Ok(()));
    let unread: Result<(), &str> = record.patch(|| Err(UNREADABLE), |_| 3, below_ten, |_| Ok(()));

    assert_eq!(invalid, Err("too large"));
    assert_eq!(unread, Err("read failed"));
    assert_eq!(*record, 2);
}

#[test]
fn a_patch_after_recovery_changes_the_stored_value() {
    let mut record = StoredRecord::restore(Err(UNREADABLE), 1_u8, 2);

    record
        .patch::<&str>(|| Ok(Some(5)), |value| value + 1, below_ten, |_| Ok(()))
        .unwrap();

    assert_eq!(*record, 6);
    assert!(!record.unsaved());
}
