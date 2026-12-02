use reqwest::{Client, StatusCode};
use serde_json::json;

use crate::domain::Notice;
use crate::ports::Notifications;

pub struct SendGrid {
    pub client: Client,
    pub api_key: String,
    pub from: String,
    pub to: String,
}

impl Notifications for SendGrid {
    async fn publish(&self, notice: Notice) -> anyhow::Result<()> {
        let response = self.request(notice).send().await?;
        anyhow::ensure!(
            response.status() == StatusCode::ACCEPTED,
            "SendGrid returned HTTP {}",
            response.status()
        );
        Ok(())
    }
}

impl SendGrid {
    fn request(&self, notice: Notice) -> reqwest::RequestBuilder {
        let (subject, body) = match notice {
            Notice::TelemetryMissing => (
                "Iron Vox: telemetry missing",
                "No aquarium telemetry in the last five minutes.",
            ),
            Notice::TelemetryRestored => (
                "Iron Vox: telemetry restored",
                "Aquarium telemetry is arriving again.",
            ),
        };
        self.client
            .post("https://api.sendgrid.com/v3/mail/send")
            .bearer_auth(&self.api_key)
            .json(&json!({
                "personalizations": [{"to": [{"email": self.to}]}],
                "from": {"email": self.from},
                "subject": subject,
                "content": [{"type": "text/plain", "value": body}]
            }))
    }
}

#[cfg(test)]
mod tests;
