use super::*;
use crate::domain::Notice;

#[test]
fn sends_each_notice_to_the_configured_recipient() {
    let mailer = SendGrid {
        client: Client::new(),
        api_key: "test-key".into(),
        from: "sender@example.org".into(),
        to: "keeper@example.org".into(),
    };
    for (notice, subject) in [
        (Notice::TelemetryMissing, "Iron Vox: telemetry missing"),
        (Notice::TelemetryRestored, "Iron Vox: telemetry restored"),
        (Notice::LeakDetected, "Iron Vox: leak detected"),
        (Notice::PhLatched, "Iron Vox: pH latch tripped"),
    ] {
        let request = mailer
            .request(NotificationDto::email(notice))
            .build()
            .unwrap();
        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(
            request.url().as_str(),
            "https://api.sendgrid.com/v3/mail/send"
        );
        assert_eq!(request.headers()["authorization"], "Bearer test-key");
        let body: serde_json::Value =
            serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(body["personalizations"][0]["to"][0]["email"], mailer.to);
        assert_eq!(body["from"]["email"], mailer.from);
        assert_eq!(body["subject"], subject);
        assert_eq!(body["content"][0]["type"], "text/plain");
    }
}
