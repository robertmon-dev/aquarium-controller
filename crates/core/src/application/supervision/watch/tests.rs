use std::time::{Duration, Instant};

use super::*;

const FAST: Duration = Duration::from_secs(2);
const SLOW: Duration = Duration::from_secs(60);

fn watch() -> HeartbeatWatch {
    HeartbeatWatch::new(vec![
        (LoopName::Flood, FAST),
        (LoopName::Pumps, FAST),
        (LoopName::Lighting, SLOW),
    ])
}

fn after(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

#[test]
fn nothing_is_supervised_before_a_loop_beats() {
    let start = Instant::now();
    let mut watch = watch();
    assert_eq!(watch.check(after(start, 100_000)), Verdict::Feed);
    assert!(watch.loops(after(start, 100_000)).is_empty());
}

#[test]
fn loops_beating_within_their_budget_feed_the_watchdog() {
    let start = Instant::now();
    let mut watch = watch();
    for tick in 0..10 {
        watch.beat(LoopName::Flood, after(start, tick * 1000));
        watch.beat(LoopName::Pumps, after(start, tick * 1000));
        assert_eq!(watch.check(after(start, tick * 1000 + 500)), Verdict::Feed);
    }
}

#[test]
fn a_loop_silent_past_its_budget_stalls() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Pumps, start);
    watch.beat(LoopName::Flood, start);
    watch.beat(LoopName::Flood, after(start, 1500));
    watch.beat(LoopName::Flood, after(start, 2500));
    assert_eq!(
        watch.check(after(start, 2600)),
        Verdict::Stall(LoopName::Pumps)
    );
}

#[test]
fn a_slow_loop_may_stay_silent_up_to_its_own_budget() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Lighting, start);
    for second in 1..=59 {
        watch.beat(LoopName::Flood, after(start, second * 1000));
        assert_eq!(watch.check(after(start, second * 1000)), Verdict::Feed);
    }
    watch.beat(LoopName::Flood, after(start, 61_000));
    assert_eq!(
        watch.check(after(start, 61_000)),
        Verdict::Stall(LoopName::Lighting)
    );
}

#[test]
fn the_first_loop_in_budget_order_is_reported_and_kept_while_stalled() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Pumps, start);
    watch.beat(LoopName::Flood, start);
    watch.beat(LoopName::Lighting, after(start, 1000));
    assert_eq!(
        watch.check(after(start, 2100)),
        Verdict::Stall(LoopName::Flood)
    );
    watch.beat(LoopName::Flood, after(start, 3000));
    watch.beat(LoopName::Flood, after(start, 4000));
    assert_eq!(
        watch.check(after(start, 4100)),
        Verdict::Stall(LoopName::Flood)
    );
}

#[test]
fn one_overdue_loop_while_others_beat_names_that_loop() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Flood, start);
    watch.beat(LoopName::Pumps, start);
    watch.check(after(start, 1));
    watch.beat(LoopName::Pumps, after(start, 2000));
    assert_eq!(
        watch.check(after(start, 2100)),
        Verdict::Stall(LoopName::Flood)
    );
}

#[test]
fn no_beat_at_all_since_the_last_check_means_the_main_task_stalled() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Flood, start);
    watch.beat(LoopName::Pumps, start);
    assert_eq!(watch.check(after(start, 1)), Verdict::Feed);
    assert_eq!(
        watch.check(after(start, 2100)),
        Verdict::Stall(LoopName::Main)
    );
}

#[test]
fn a_single_supervised_loop_is_never_reported_as_the_main_task() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Flood, start);
    assert_eq!(watch.check(after(start, 1)), Verdict::Feed);
    assert_eq!(
        watch.check(after(start, 2100)),
        Verdict::Stall(LoopName::Flood)
    );
}

#[test]
fn slow_loops_alone_do_not_trip_the_main_task_rule() {
    let start = Instant::now();
    let mut watch = HeartbeatWatch::new(vec![
        (LoopName::Lighting, SLOW),
        (LoopName::SumpLight, Duration::from_secs(20)),
    ]);
    watch.beat(LoopName::Lighting, start);
    watch.beat(LoopName::SumpLight, start);
    assert_eq!(watch.check(after(start, 1)), Verdict::Feed);
    assert_eq!(watch.check(after(start, 2100)), Verdict::Feed);
}

#[test]
fn a_loop_that_beats_again_recovers_once() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Flood, start);
    watch.beat(LoopName::Pumps, start);
    watch.check(after(start, 1));
    watch.beat(LoopName::Pumps, after(start, 2000));
    assert_eq!(
        watch.check(after(start, 2100)),
        Verdict::Stall(LoopName::Flood)
    );
    watch.beat(LoopName::Flood, after(start, 2200));
    watch.beat(LoopName::Pumps, after(start, 2200));
    assert_eq!(
        watch.check(after(start, 2300)),
        Verdict::Recovered(LoopName::Flood)
    );
    watch.beat(LoopName::Flood, after(start, 3000));
    watch.beat(LoopName::Pumps, after(start, 3000));
    assert_eq!(watch.check(after(start, 3100)), Verdict::Feed);
}

#[test]
fn unknown_loops_are_ignored() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Debug, start);
    assert!(watch.loops(after(start, 100_000)).is_empty());
    assert_eq!(watch.check(after(start, 100_000)), Verdict::Feed);
}

#[test]
fn loops_report_silence_longest_gap_and_budget_in_budget_order() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Lighting, start);
    watch.beat(LoopName::Flood, start);
    watch.beat(LoopName::Flood, after(start, 1200));
    watch.beat(LoopName::Flood, after(start, 1500));
    let loops = watch.loops(after(start, 2000));
    assert_eq!(
        loops,
        [
            LoopHealthDto {
                name: LoopName::Flood,
                silent_ms: 500,
                max_silent_ms: 1200,
                budget_ms: 2000,
            },
            LoopHealthDto {
                name: LoopName::Lighting,
                silent_ms: 2000,
                max_silent_ms: 2000,
                budget_ms: 60_000,
            },
        ]
    );
}

#[test]
fn a_main_task_stall_is_kept_while_another_loop_is_still_overdue() {
    let start = Instant::now();
    let mut watch = watch();
    watch.beat(LoopName::Flood, start);
    watch.beat(LoopName::Pumps, start);
    assert_eq!(watch.check(after(start, 1)), Verdict::Feed);
    assert_eq!(
        watch.check(after(start, 2100)),
        Verdict::Stall(LoopName::Main)
    );
    watch.beat(LoopName::Flood, after(start, 2200));
    assert_eq!(
        watch.check(after(start, 2300)),
        Verdict::Stall(LoopName::Main)
    );
}

#[test]
fn the_main_task_and_duplicate_budgets_are_not_supervised_loops() {
    let start = Instant::now();
    let mut watch = HeartbeatWatch::new(vec![
        (LoopName::Main, FAST),
        (LoopName::Flood, FAST),
        (LoopName::Flood, SLOW),
    ]);
    watch.beat(LoopName::Main, start);
    watch.beat(LoopName::Flood, start);
    let loops = watch.loops(after(start, 100));
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].name, LoopName::Flood);
    assert_eq!(loops[0].budget_ms, 2000);
}

const GRACE: Duration = Duration::from_secs(30);

#[test]
fn a_registered_loop_is_tracked_before_it_beats() {
    let start = Instant::now();
    let mut watch = watch();
    watch.register(LoopName::Pumps, start, GRACE);
    let loops = watch.loops(after(start, 1000));
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].name, LoopName::Pumps);
    assert_eq!(loops[0].silent_ms, 0);
    assert!(!watch.ready());
}

#[test]
fn a_registered_loop_that_never_beats_stalls_after_grace_and_budget() {
    let start = Instant::now();
    let mut watch = watch();
    watch.register(LoopName::Pumps, start, GRACE);
    assert_eq!(watch.check(after(start, 31_900)), Verdict::Feed);
    assert_eq!(
        watch.check(after(start, 32_100)),
        Verdict::Stall(LoopName::Pumps)
    );
}

#[test]
fn the_first_beat_ends_the_grace_and_marks_the_loop_ready() {
    let start = Instant::now();
    let mut watch = watch();
    watch.register(LoopName::Pumps, start, GRACE);
    watch.register(LoopName::Flood, start, GRACE);
    watch.beat(LoopName::Pumps, after(start, 1000));
    assert!(!watch.ready());
    watch.beat(LoopName::Flood, after(start, 1500));
    assert!(watch.ready());
    assert_eq!(watch.check(after(start, 2000)), Verdict::Feed);
    watch.beat(LoopName::Pumps, after(start, 3000));
    assert_eq!(
        watch.check(after(start, 3600)),
        Verdict::Stall(LoopName::Flood)
    );
}

#[test]
fn nothing_is_ready_without_a_tracked_loop() {
    assert!(!watch().ready());
}

#[test]
fn registering_unknown_main_or_tracked_loops_changes_nothing() {
    let start = Instant::now();
    let mut watch = watch();
    watch.register(LoopName::Co2, start, GRACE);
    watch.register(LoopName::Main, start, GRACE);
    assert!(watch.loops(start).is_empty());
    watch.beat(LoopName::Pumps, start);
    watch.register(LoopName::Pumps, after(start, 5000), GRACE);
    assert!(watch.ready());
    assert_eq!(watch.check(after(start, 1000)), Verdict::Feed);
}
