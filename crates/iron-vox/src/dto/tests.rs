use std::time::{Duration, UNIX_EPOCH};

use serde_json::json;

use super::*;

#[test]
fn queued_mail_carries_its_kind_and_channel_and_older_jobs_remain_readable() {
    let dto = NotificationDto::email(Notice::TelemetryMissing);
    let value = serde_json::to_value(dto).unwrap();
    assert_eq!(value, json!({"channel":"email","kind":"telemetry_missing"}));
    for payload in [value, json!("telemetry_missing")] {
        let job: QueuedNotification = serde_json::from_value(payload).unwrap();
        assert_eq!(job.into_dto().kind, Notice::TelemetryMissing);
    }
    assert!(serde_json::from_value::<QueuedNotification>(
        json!({"kind":"telemetry_restored","channel":"unknown"})
    )
    .is_err());
}

#[test]
fn a_temperature_alert_keeps_its_value_through_the_queue() {
    let alert = Alert {
        notice: Notice::TemperatureHigh,
        celsius: Some(30.5),
        subject: None,
        debug: false,
    };
    let queued =
        serde_json::to_value(NotificationDto::new(alert, NotificationChannel::Sms, None)).unwrap();
    assert_eq!(
        queued,
        json!({"channel":"sms","kind":"temperature_high","celsius":30.5})
    );
    let job: QueuedNotification = serde_json::from_value(queued).unwrap();
    assert_eq!(job.into_dto().alert(), alert);
}

#[test]
fn a_late_delivery_says_how_long_ago_the_alert_was_raised() {
    let raised = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let job = NotificationDto::new(Notice::LeakDetected.into(), NotificationChannel::Sms, None)
        .raised(raised);
    let queued = serde_json::to_value(job).unwrap();
    assert_eq!(queued["raised_at_epoch_s"], 1_700_000_000_u64);
    let job: QueuedNotification = serde_json::from_value(queued).unwrap();
    let job = job.into_dto();
    let after = |seconds| job.message(raised + Duration::from_secs(seconds));
    assert_eq!(after(119), "Leak detected at the aquarium.");
    assert_eq!(
        after(120),
        "Leak detected at the aquarium. Raised 2 min ago."
    );
    assert_eq!(
        after(11_520),
        "Leak detected at the aquarium. Raised 3 h 12 min ago."
    );
}
