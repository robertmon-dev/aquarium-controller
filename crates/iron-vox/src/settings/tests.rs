use std::collections::HashMap;

use super::*;
use crate::dto::NotificationChannel;

fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |name| map.get(name).cloned()
}

const VAPID_KEY: &str = "IQ9Ur0ykXoHS9gzfYX0aBjy9lvdrjx_PFUXmie9YRcY";

const OBSERVER: &[(&str, &str)] = &[
    ("REDIS_URL", "redis://redis:6379"),
    ("INFLUX_URL", "http://influxdb:8086"),
    ("INFLUX_ORG", "home"),
    ("INFLUX_BUCKET", "aquarium"),
];

#[test]
fn observer_defaults_leave_every_channel_unavailable() {
    let settings = ObserverSettings::from_vars(vars(OBSERVER)).unwrap();
    assert_eq!(settings.available, Availability::default());
    assert_eq!(settings.delivery_attempts, 12);
    assert_eq!(settings.monitor.poll_interval, Duration::from_secs(30));
    assert_eq!(
        settings.monitor.thresholds.outage_after,
        Duration::from_secs(300)
    );
    assert_eq!(
        settings.monitor.thresholds.recovery_after,
        Duration::from_secs(120)
    );
    let SourceSettings::Influx(influx) = settings.source else {
        panic!("InfluxDB is the source without DEVICE_URL");
    };
    assert_eq!(
        influx.endpoint.as_str(),
        "http://influxdb:8086/api/v2/query"
    );
    assert_eq!(settings.monitor.alarms.min_c, 24.0);
    assert_eq!(settings.monitor.alarms.max_c, 29.0);
}

#[test]
fn the_stall_limit_covers_two_polls_and_at_least_a_minute() {
    for (poll, stall) in [("10", 60), ("30", 60), ("120", 240)] {
        let mut pairs = OBSERVER.to_vec();
        pairs.push(("POLL_INTERVAL_S", poll));
        let settings = ObserverSettings::from_vars(vars(&pairs)).unwrap();
        assert_eq!(
            settings.monitor.thresholds.stall_after,
            Duration::from_secs(stall)
        );
    }
}

#[test]
fn browser_push_needs_both_the_worker_and_a_public_key() {
    let mut pairs = OBSERVER.to_vec();
    pairs.push(("WORKERS", "push"));
    let without = ObserverSettings::from_vars(vars(&pairs)).unwrap().available;
    assert!(without.has(NotificationChannel::MobilePush));
    assert!(!without.has(NotificationChannel::WebPush));
    pairs.push(("VAPID_PUBLIC_KEY", "public"));
    let with = ObserverSettings::from_vars(vars(&pairs)).unwrap().available;
    assert!(with.has(NotificationChannel::WebPush));
    assert!(!with.has(NotificationChannel::Email));
}

#[test]
fn reports_every_problem_at_once() {
    let error = WorkerSettings::from_vars(vars(&[
        ("WORKERS", "mail, sms,pigeon"),
        ("SMS_CONCURRENCY", "0"),
        ("MAIL_FROM", "a@example.org"),
    ]))
    .unwrap_err()
    .to_string();
    for expected in [
        "pigeon",
        "REDIS_URL",
        "SENDGRID_API_KEY",
        "MAIL_TO",
        "TWILIO_ACCOUNT_SID",
        "SMS_CONCURRENCY",
    ] {
        assert!(error.contains(expected), "{expected} missing in {error}");
    }
    assert!(!error.contains("MAIL_FROM"));
}

#[test]
fn reads_only_the_secrets_of_enabled_channels() {
    let settings = WorkerSettings::from_vars(vars(&[
        ("REDIS_URL", "redis://redis:6379"),
        ("WORKERS", "push"),
        ("PUSH_CONCURRENCY", "4"),
    ]))
    .unwrap();
    assert!(settings.mail.is_none() && settings.sms.is_none());
    let push = settings.push.unwrap();
    assert_eq!(push.concurrency, 4);
    assert!(push.vapid.is_none());
}

#[test]
fn a_lone_public_key_stops_the_worker_before_browsers_subscribe_in_vain() {
    let error = WorkerSettings::from_vars(vars(&[
        ("REDIS_URL", "redis://redis:6379"),
        ("WORKERS", "push"),
        ("VAPID_PUBLIC_KEY", "public"),
    ]))
    .unwrap_err()
    .to_string();
    assert!(error.contains("VAPID_PRIVATE_KEY"));
    assert!(error.contains("VAPID_SUBJECT"));
}

#[test]
fn vapid_variables_come_together() {
    let error = WorkerSettings::from_vars(vars(&[
        ("REDIS_URL", "redis://redis:6379"),
        ("WORKERS", "push"),
        ("VAPID_PRIVATE_KEY", VAPID_KEY),
    ]))
    .unwrap_err()
    .to_string();
    assert!(error.contains("VAPID_PUBLIC_KEY"));
    assert!(error.contains("VAPID_SUBJECT"));
}

fn push_with_vapid_key(key: &str) -> Result<WorkerSettings> {
    WorkerSettings::from_vars(vars(&[
        ("REDIS_URL", "redis://redis:6379"),
        ("WORKERS", "push"),
        ("VAPID_PUBLIC_KEY", "public"),
        ("VAPID_PRIVATE_KEY", key),
        ("VAPID_SUBJECT", "mailto:keeper@example.org"),
    ]))
}

#[test]
fn accepts_a_32_byte_vapid_private_key() {
    let settings = push_with_vapid_key(VAPID_KEY).unwrap();
    assert!(settings.push.unwrap().vapid.is_some());
}

#[test]
fn rejects_a_65_byte_vapid_private_key_without_printing_it() {
    let public_key =
        "BMjQIp55pdbU8pfCBKyXcZjlmER_mXt5LqNrN1hrXbdBS5EnhIbMu3Au-RV53iIpztzNXkGI56BFB1udQ8Bq_H4";
    let error = push_with_vapid_key(public_key).unwrap_err().to_string();
    assert!(error.contains("VAPID_PRIVATE_KEY"));
    assert!(!error.contains(public_key));
}

#[test]
fn rejects_a_vapid_private_key_that_is_not_base64() {
    let error = push_with_vapid_key("not a key!").unwrap_err().to_string();
    assert!(error.contains("VAPID_PRIVATE_KEY"));
    assert!(!error.contains("not a key!"));
}

#[test]
fn debug_output_hides_secrets() {
    let mut pairs = OBSERVER.to_vec();
    pairs.push(("INFLUX_READ_TOKEN", "very-secret"));
    pairs.push(("IRON_VOX_TOKEN", "also-secret"));
    let printed = format!("{:?}", ObserverSettings::from_vars(vars(&pairs)).unwrap());
    assert!(!printed.contains("secret"));
}

#[test]
fn debug_output_hides_the_device_read_token() {
    let settings = ObserverSettings::from_vars(vars(&[
        ("REDIS_URL", "redis://redis:6379"),
        ("DEVICE_URL", "http://192.168.1.50"),
        ("DEVICE_READ_TOKEN", "read-key-secret"),
    ]))
    .unwrap();
    let printed = format!("{settings:?}");
    assert!(printed.contains("192.168.1.50"));
    assert!(!printed.contains("read-key-secret"));
}

#[test]
fn a_device_url_replaces_influx_and_polls_faster() {
    let settings = ObserverSettings::from_vars(vars(&[
        ("REDIS_URL", "redis://redis:6379"),
        ("DEVICE_URL", "http://192.168.1.50"),
        ("DEVICE_READ_TOKEN", "device-token"),
        ("SNAPSHOT_KEEP_DAYS", "7"),
        ("TEMP_MAX_C", "28.5"),
    ]))
    .unwrap();
    let SourceSettings::Device(device) = settings.source else {
        panic!("the controller is the source");
    };
    assert_eq!(
        device.endpoint.as_str(),
        "http://192.168.1.50/api/telemetry"
    );
    assert_eq!(device.snapshot_every, Duration::from_secs(60));
    assert_eq!(device.snapshot_keep, Duration::from_secs(7 * 86_400));
    assert_eq!(settings.monitor.poll_interval, Duration::from_secs(10));
    assert_eq!(settings.monitor.alarms.max_c, 28.5);
}

#[test]
fn a_device_source_needs_its_token_and_a_sensible_temperature_range() {
    let error = ObserverSettings::from_vars(vars(&[
        ("REDIS_URL", "redis://redis:6379"),
        ("DEVICE_URL", "192.168.1.50"),
        ("TEMP_MIN_C", "29"),
        ("TEMP_MAX_C", "29"),
    ]))
    .unwrap_err()
    .to_string();
    for expected in ["DEVICE_URL", "DEVICE_READ_TOKEN", "TEMP_MAX_C"] {
        assert!(error.contains(expected), "{expected} missing in {error}");
    }
    assert!(!error.contains("INFLUX"));
}

fn debug_reminder(hours: Option<&str>) -> Result<Option<Duration>> {
    let mut pairs = OBSERVER.to_vec();
    pairs.extend(hours.map(|hours| ("DEBUG_REMIND_AFTER_H", hours)));
    ObserverSettings::from_vars(vars(&pairs)).map(|settings| settings.monitor.alarms.remind_every)
}

#[test]
fn debug_reminders_come_every_two_hours_by_default_and_can_be_switched_off() {
    assert_eq!(
        debug_reminder(None).unwrap(),
        Some(Duration::from_secs(7200))
    );
    assert_eq!(debug_reminder(Some("0")).unwrap(), None);
    assert_eq!(
        debug_reminder(Some("6")).unwrap(),
        Some(Duration::from_secs(21_600))
    );
    let error = debug_reminder(Some("abc")).unwrap_err().to_string();
    assert!(
        error.contains("DEBUG_REMIND_AFTER_H must be a number of at least 0"),
        "{error}"
    );
}

#[test]
fn writes_are_keyed_by_iron_vox_token_and_never_by_the_device_token() {
    let mut pairs = OBSERVER.to_vec();
    pairs.push(("API_TOKEN", "device-write-token"));
    let unset = ObserverSettings::from_vars(vars(&pairs)).unwrap();
    assert_eq!(unset.api.token.expose(), "");
    pairs.push(("IRON_VOX_TOKEN", "own-key"));
    let set = ObserverSettings::from_vars(vars(&pairs)).unwrap();
    assert_eq!(set.api.token.expose(), "own-key");
}
