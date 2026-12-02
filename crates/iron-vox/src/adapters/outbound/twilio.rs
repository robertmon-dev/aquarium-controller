use std::time::SystemTime;

use reqwest::{Client, RequestBuilder, StatusCode};

use super::rejection::rejected;
use crate::dto::NotificationDto;
use crate::ports::{Delivery, DeliveryError};

pub struct Twilio {
    pub client: Client,
    pub account: String,
    pub auth_token: String,
    pub from: String,
    pub to: String,
}

impl Twilio {
    fn request(&self, job: NotificationDto) -> RequestBuilder {
        self.client
            .post(format!(
                "https://api.twilio.com/2010-04-01/Accounts/{}/Messages.json",
                self.account
            ))
            .basic_auth(&self.account, Some(&self.auth_token))
            .form(&[
                ("From", self.from.as_str()),
                ("To", self.to.as_str()),
                ("Body", job.message(SystemTime::now()).as_str()),
            ])
    }
}

impl Delivery for Twilio {
    async fn deliver(&self, job: NotificationDto) -> Result<(), DeliveryError> {
        let response = self
            .request(job)
            .send()
            .await
            .map_err(|error| anyhow::Error::from(error.without_url()))?;
        match response.status() {
            StatusCode::CREATED => Ok(()),
            status => Err(rejected("Twilio", status)),
        }
    }
}

#[cfg(test)]
mod tests;
