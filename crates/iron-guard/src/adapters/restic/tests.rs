use std::time::{Duration, UNIX_EPOCH};

use super::*;

#[test]
fn reads_the_snapshot_list() {
    let listing = br#"[{"short_id":"1a2b3c4d","time":"2023-11-14T23:13:20.123456789+01:00","paths":["/work/current"]}]"#;
    let snapshots = parse_snapshots(listing).unwrap();
    assert_eq!(snapshots[0].id, "1a2b3c4d");
    let taken = snapshots[0].taken.duration_since(UNIX_EPOCH).unwrap();
    assert_eq!(
        taken.as_secs(),
        Duration::from_secs(1_700_000_000).as_secs()
    );
}

#[test]
fn an_empty_repository_has_no_snapshots() {
    assert!(parse_snapshots(b"[]").unwrap().is_empty());
    assert!(parse_snapshots(b"null").unwrap().is_empty());
}

#[test]
fn retention_groups_by_host_so_that_changing_paths_do_not_keep_everything() {
    let arguments = forget_arguments(Retention {
        daily: 7,
        weekly: 0,
    });
    let joined = arguments.join(" ");
    assert!(joined.contains("--group-by host"), "{joined}");
    assert!(joined.contains("--keep-daily 7"), "{joined}");
    assert!(!joined.contains("--keep-weekly"), "{joined}");
}
