use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;

const SCHEDULE: Schedule = Schedule {
    every: Duration::from_secs(86_400),
    retry: Duration::from_secs(3600),
};

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds)
}

#[test]
fn a_stack_never_backed_up_is_due_at_once() {
    assert_eq!(SCHEDULE.wait(&History::default(), at(0)), Duration::ZERO);
}

#[test]
fn the_next_backup_follows_the_last_success_across_restarts() {
    let history = History {
        last_success: Some(at(0)),
        ..History::default()
    };
    assert_eq!(
        SCHEDULE.wait(&history, at(3600)),
        Duration::from_secs(82_800)
    );
    assert_eq!(SCHEDULE.wait(&history, at(90_000)), Duration::ZERO);
}

#[test]
fn a_failure_is_retried_after_an_hour() {
    let history = History::default().failed(Stage::InfluxDump, at(0));
    assert_eq!(SCHEDULE.wait(&history, at(600)), Duration::from_secs(3000));
}

#[test]
fn a_clock_that_jumped_back_never_postpones_by_more_than_the_interval() {
    let history = History {
        last_success: Some(at(1_000_000)),
        ..History::default()
    };
    assert_eq!(SCHEDULE.wait(&history, at(0)), SCHEDULE.every);
}

#[test]
fn a_newer_snapshot_made_by_hand_clears_an_older_failure() {
    let history = History::default().failed(Stage::Retention, at(0));
    let seen = history.listed(Some(at(100)));
    assert_eq!(seen.failure(), None);
    assert_eq!(seen.last_success, Some(at(100)));
    let stale = history.listed(Some(at(0) - Duration::from_secs(1)));
    assert_eq!(stale.failure(), Some(Stage::Retention));
}

#[test]
fn an_unreadable_repository_is_reported_until_it_can_be_listed_again() {
    let history = History::default().unreadable();
    assert_eq!(history.failure(), Some(Stage::Repository));
    assert_eq!(history.listed(None).failure(), None);
}
