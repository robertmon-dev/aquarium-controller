use reqwest::{Client, StatusCode};
use serde_json::json;

use super::rejection::rejected;
use crate::domain::Notice;
use crate::dto::NotificationDto;
use crate::ports::{Delivery, DeliveryError};

pub struct SendGrid {
    pub client: Client,
    pub api_key: String,
    pub from: String,
    pub to: String,
}

impl Delivery for SendGrid {
    async fn deliver(&self, job: NotificationDto) -> Result<(), DeliveryError> {
        let response = self
            .request(job.kind)
            .send()
            .await
            .map_err(anyhow::Error::from)?;
        match response.status() {
            StatusCode::ACCEPTED => Ok(()),
            status => Err(rejected("SendGrid", status)),
        }
    }
}

impl SendGrid {
    fn request(&self, notice: Notice) -> reqwest::RequestBuilder {
        let subject = match notice {
            Notice::TelemetryMissing => "Iron Vox: telemetry missing",
            Notice::TelemetryRestored => "Iron Vox: telemetry restored",
        };
        self.client
            .post("https://api.sendgrid.com/v3/mail/send")
            .bearer_auth(&self.api_key)
            .json(&json!({
                "personalizations": [{"to": [{"email": self.to}]}],
                "from": {"email": self.from},
                "subject": subject,
                "content": [{"type": "text/plain", "value": notice.message()}]
            }))
    }
}

#[cfg(test)]
mod tests;
