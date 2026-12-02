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
