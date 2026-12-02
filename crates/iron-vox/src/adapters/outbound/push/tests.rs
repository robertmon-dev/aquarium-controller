use reqwest::StatusCode;
use serde_json::{json, Value};

use super::*;
use crate::domain::Notice;

#[test]
fn addresses_the_android_channel_and_authenticates_when_configured() {
    let request = expo_request(
        &Client::new(),
        Some("access"),
        "ExponentPushToken[abc]",
        NotificationDto::email(Notice::TelemetryMissing),
    )
    .build()
    .unwrap();
    assert_eq!(request.headers()["authorization"], "Bearer access");
    let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
    assert_eq!(body["to"], "ExponentPushToken[abc]");
    assert_eq!(body["channelId"], "aquarium");
    assert_eq!(body["data"]["kind"], "telemetry_missing");
}

#[test]
fn reads_expo_tickets() {
    let accepted = json!({"data":{"status":"ok","id":"1"}});
    assert_eq!(expo_outcome(&accepted).unwrap(), Outcome::Accepted);
    let gone = json!({"data":{"status":"error","details":{"error":"DeviceNotRegistered"}}});
    assert_eq!(expo_outcome(&gone).unwrap(), Outcome::Expired);
    let limited = json!({"data":{"status":"error","details":{"error":"MessageRateExceeded"}}});
    assert!(expo_outcome(&limited).is_err());
}

#[test]
fn reads_web_push_statuses() {
    for gone in [StatusCode::NOT_FOUND, StatusCode::GONE] {
        assert_eq!(web_push_outcome(gone).unwrap(), Outcome::Expired);
    }
    assert_eq!(
        web_push_outcome(StatusCode::CREATED).unwrap(),
        Outcome::Accepted
    );
    assert!(matches!(
        web_push_outcome(StatusCode::FORBIDDEN),
        Err(DeliveryError::Permanent(_))
    ));
    assert!(matches!(
        web_push_outcome(StatusCode::INTERNAL_SERVER_ERROR),
        Err(DeliveryError::Transient(_))
    ));
}
