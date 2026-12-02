use super::*;

#[test]
fn delay_doubles_and_stays_in_the_upper_half() {
    for (attempt, full) in [(1, 5_000), (2, 10_000), (3, 20_000), (11, 5_120_000)] {
        assert_eq!(jittered_delay(attempt, |range| *range.start()), full / 2);
        assert_eq!(jittered_delay(attempt, |range| *range.end()), full);
    }
}

#[test]
fn huge_attempt_numbers_do_not_overflow() {
    assert!(jittered_delay(u32::MAX, |range| *range.end()) > 0);
}
