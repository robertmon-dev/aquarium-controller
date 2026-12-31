use super::*;

const BOOT: [u8; BOOT_LEN] = [1, 2, 3, 4, 5, 6, 7, 8];

#[test]
fn a_timestamp_inside_the_window_is_fresh() {
    let clock = DeviceClock::new(BOOT);
    assert!(clock.fresh_at(100, &BOOT, 70));
    assert!(clock.fresh_at(100, &BOOT, 100));
    assert!(clock.fresh_at(100, &BOOT, 130));
}

#[test]
fn a_timestamp_outside_the_window_is_stale() {
    let clock = DeviceClock::new(BOOT);
    assert!(!clock.fresh_at(100, &BOOT, 69));
    assert!(!clock.fresh_at(100, &BOOT, 131));
}

#[test]
fn a_signature_from_another_boot_is_stale() {
    let clock = DeviceClock::new(BOOT);
    assert!(!clock.fresh_at(100, &[0; BOOT_LEN], 100));
}

#[test]
fn the_dto_names_the_boot_in_hex() {
    let dto = DeviceClock::new(BOOT).dto();
    assert_eq!(dto.boot, "0102030405060708");
    assert_eq!(dto.now, 0);
}
