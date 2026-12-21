use std::time::Duration;

use super::*;

#[test]
fn the_device_time_advances_with_the_monotonic_clock() {
    let known = KnownClock {
        boot: [9; BOOT_LEN],
        device_now: 100,
        synced_at: Instant::now() - Duration::from_secs(25),
    };
    let (boot, now) = known.now();
    assert_eq!(boot, [9; BOOT_LEN]);
    assert!((125..=126).contains(&now), "unexpected device time {now}");
}

#[test]
fn the_device_time_saturates_instead_of_wrapping() {
    let known = KnownClock {
        boot: [0; BOOT_LEN],
        device_now: u32::MAX - 1,
        synced_at: Instant::now() - Duration::from_secs(10),
    };
    assert_eq!(known.now().1, u32::MAX);
}
