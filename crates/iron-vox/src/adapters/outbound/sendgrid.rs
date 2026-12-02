use std::time::SystemTime;

use reqwest::{Client, StatusCode};
use serde_json::json;

use super::rejection::rejected;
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
            .request(job)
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
    fn request(&self, job: NotificationDto) -> reqwest::RequestBuilder {
        let subject = format!("Iron Vox: {}", job.kind.title());
        self.client
            .post("https://api.sendgrid.com/v3/mail/send")
            .bearer_auth(&self.api_key)
            .json(&json!({
                "personalizations": [{"to": [{"email": self.to}]}],
                "from": {"email": self.from},
                "subject": subject,
                "content": [{"type": "text/plain", "value": job.message(SystemTime::now())}]
            }))
    }
}

#[cfg(test)]
mod tests;
