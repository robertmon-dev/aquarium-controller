use super::*;
use crate::domain::Notice;

#[test]
fn posts_the_notice_to_the_configured_number() {
    let twilio = Twilio {
        client: Client::new(),
        account: "AC1".into(),
        auth_token: "token".into(),
        from: "+48000000001".into(),
        to: "+48000000002".into(),
    };
    for (notice, text) in [
        (Notice::TelemetryMissing, "No+recent+aquarium+telemetry."),
        (
            Notice::TelemetryRestored,
            "Aquarium+telemetry+is+arriving+again.",
        ),
    ] {
        let request = twilio
            .request(NotificationDto::email(notice))
            .build()
            .unwrap();
        assert_eq!(
            request.url().as_str(),
            "https://api.twilio.com/2010-04-01/Accounts/AC1/Messages.json"
        );
        let body = std::str::from_utf8(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(body.contains("To=%2B48000000002"));
        assert!(body.contains("From=%2B48000000001"));
        assert!(body.contains(&format!("Body={text}")));
    }
}
