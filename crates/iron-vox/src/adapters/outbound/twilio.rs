use crate::{dto::NotificationDto, ports::Delivery};
use reqwest::{Client, StatusCode};

pub struct Twilio {
    pub client: Client,
    pub account: String,
    pub auth_token: String,
    pub from: String,
    pub to: String,
}

impl Delivery for Twilio {
    async fn deliver(&self, job: NotificationDto) -> anyhow::Result<()> {
        let response = self
            .client
            .post(format!(
                "https://api.twilio.com/2010-04-01/Accounts/{}/Messages.json",
                self.account
            ))
            .basic_auth(&self.account, Some(&self.auth_token))
            .form(&[
                ("From", self.from.as_str()),
                ("To", self.to.as_str()),
                ("Body", job.kind.message()),
            ])
            .send()
            .await?;
        anyhow::ensure!(
            response.status() == StatusCode::CREATED,
            "Twilio returned HTTP {}",
            response.status()
        );
        Ok(())
    }
}
