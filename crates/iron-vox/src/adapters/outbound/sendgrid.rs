use reqwest::{Client, StatusCode};
use serde_json::json;

use super::rejection::rejected;
use crate::domain::Alert;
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
            .request(job.alert())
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
    fn request(&self, alert: Alert) -> reqwest::RequestBuilder {
        let subject = format!("Iron Vox: {}", alert.notice.title());
        self.client
            .post("https://api.sendgrid.com/v3/mail/send")
            .bearer_auth(&self.api_key)
            .json(&json!({
                "personalizations": [{"to": [{"email": self.to}]}],
                "from": {"email": self.from},
                "subject": subject,
                "content": [{"type": "text/plain", "value": alert.message()}]
            }))
    }
}

#[cfg(test)]
mod tests;
