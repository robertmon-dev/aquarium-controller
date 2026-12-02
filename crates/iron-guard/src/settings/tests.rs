use std::collections::HashMap;

use super::*;

fn from(pairs: &[(&str, &str)]) -> Result<Settings> {
    let vars: HashMap<_, _> = pairs.iter().copied().collect();
    Settings::from_vars(|name| vars.get(name).map(|value| (*value).to_owned()))
}

const COMPLETE: [(&str, &str); 8] = [
    ("RESTIC_PASSWORD", "secret"),
    ("INFLUX_URL", "http://influxdb:8086"),
    ("INFLUX_ADMIN_TOKEN", "token"),
    ("INFLUX_ORG", "home"),
    ("INFLUX_BUCKET", "aquarium"),
    ("PGHOST", "postgres"),
    ("PGUSER", "iron_vox"),
    ("PGDATABASE", "iron_vox"),
];

#[test]
fn without_a_repository_password_the_guard_stays_unconfigured() {
    assert!(matches!(from(&[]).unwrap(), Settings::Unconfigured));
    assert!(matches!(
        from(&[("RESTIC_PASSWORD", "  ")]).unwrap(),
        Settings::Unconfigured
    ));
}

#[test]
fn defaults_fill_in_the_rest() {
    let Settings::Configured(config) = from(&COMPLETE).unwrap() else {
        panic!("not configured");
    };
    assert_eq!(config.repository, "/backups");
    assert_eq!(config.every.as_secs(), 24 * 3600);
    assert_eq!((config.keep.daily, config.keep.weekly), (7, 4));
    assert_eq!(config.min_free_mb, 500);
    assert!(!format!("{config:?}").contains("secret"));
}

#[test]
fn every_problem_is_reported_at_once() {
    let error = from(&[("RESTIC_PASSWORD", "x"), ("BACKUP_EVERY_H", "0")]).unwrap_err();
    let report = error.to_string();
    for name in [
        "INFLUX_URL",
        "INFLUX_ADMIN_TOKEN",
        "PGHOST",
        "BACKUP_EVERY_H",
    ] {
        assert!(report.contains(name), "{report}");
    }
}
