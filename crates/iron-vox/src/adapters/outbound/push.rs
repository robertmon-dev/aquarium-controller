use std::time::SystemTime;

use anyhow::{anyhow, ensure, Result};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{json, Value};
use web_push::{
    request_builder, ContentEncoding, SubscriptionInfo, VapidSignatureBuilder,
    WebPushMessageBuilder,
};

use super::postgres::PostgresPreferences;
use super::rejection::rejected;
use crate::dto::{NotificationDto, PushSubscription};
use crate::ports::{Delivery, DeliveryError};

pub struct Push {
    pub client: Client,
    pub db: PostgresPreferences,
    pub expo_access_token: Option<String>,
    pub vapid_private_key: String,
    pub vapid_subject: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Accepted,
    Expired,
}

fn expo_request(
    client: &Client,
    access_token: Option<&str>,
    token: &str,
    job: NotificationDto,
) -> RequestBuilder {
    let request = client
        .post("https://exp.host/--/api/v2/push/send")
        .json(&json!({
            "to": token,
            "title": "Iron Vox",
            "body": job.message(SystemTime::now()),
            "sound": "default",
            "channelId": "aquarium",
            "data": {"kind": job.kind},
        }));
    match access_token {
        Some(key) => request.bearer_auth(key),
        None => request,
    }
}

fn web_push_outcome(status: StatusCode) -> Result<Outcome, DeliveryError> {
    match status {
        StatusCode::NOT_FOUND | StatusCode::GONE => Ok(Outcome::Expired),
        status if status.is_success() => Ok(Outcome::Accepted),
        status => Err(rejected("Web Push", status)),
    }
}

fn expo_outcome(reply: &Value) -> Result<Outcome> {
    let ticket = &reply["data"];
    if ticket["details"]["error"] == "DeviceNotRegistered" {
        return Ok(Outcome::Expired);
    }
    ensure!(
        ticket["status"] == "ok" && ticket["id"].is_string(),
        "Expo did not accept the notification: {}",
        ticket["details"]["error"]
    );
    Ok(Outcome::Accepted)
}

impl Push {
    async fn mobile(&self, token: &str, job: NotificationDto) -> Result<Outcome, DeliveryError> {
        let response = expo_request(&self.client, self.expo_access_token.as_deref(), token, job)
            .send()
            .await
            .map_err(anyhow::Error::from)?;
        if !response.status().is_success() {
            return Err(rejected("Expo", response.status()));
        }
        let reply: Value = response.json().await.map_err(anyhow::Error::from)?;
        Ok(expo_outcome(&reply)?)
    }

    fn signed_request(
        &self,
        sub: &SubscriptionInfo,
        job: NotificationDto,
    ) -> Result<RequestBuilder> {
        ensure!(
            !self.vapid_private_key.is_empty() && !self.vapid_subject.is_empty(),
            "VAPID is not configured"
        );
        let mut signature = VapidSignatureBuilder::from_base64(&self.vapid_private_key, sub)?;
        signature.add_claim("sub", self.vapid_subject.as_str());
        let payload = serde_json::to_vec(
            &json!({"title":"Iron Vox","body":job.message(SystemTime::now()),"kind":job.kind}),
        )?;
        let mut message = WebPushMessageBuilder::new(sub);
        message.set_ttl(300);
        message.set_payload(ContentEncoding::Aes128Gcm, &payload);
        message.set_vapid_signature(signature.build()?);
        let (parts, ciphertext) =
            request_builder::build_request::<Vec<u8>>(message.build()?).into_parts();
        let mut request = self.client.post(&sub.endpoint).body(ciphertext);
        for (name, value) in &parts.headers {
            request = request.header(name.as_str(), value.as_bytes());
        }
        Ok(request)
    }

    async fn browser(
        &self,
        sub: SubscriptionInfo,
        job: NotificationDto,
    ) -> Result<Outcome, DeliveryError> {
        let response = self
            .signed_request(&sub, job)?
            .send()
            .await
            .map_err(|error| anyhow::Error::from(error.without_url()))?;
        web_push_outcome(response.status())
    }
}

impl Delivery for Push {
    async fn deliver(&self, job: NotificationDto) -> Result<(), DeliveryError> {
        let id = job
            .subscription_id
            .ok_or_else(|| DeliveryError::Permanent(anyhow!("missing push subscription id")))?;
        let Some(sub) = self.db.subscription(job.channel, id).await? else {
            return Ok(());
        };
        let outcome = match sub {
            PushSubscription::MobilePush { token } => self.mobile(&token, job).await?,
            PushSubscription::WebPush {
                endpoint,
                p256dh,
                auth,
            } => {
                self.browser(SubscriptionInfo::new(endpoint, p256dh, auth), job)
                    .await?
            }
        };
        if outcome == Outcome::Expired {
            self.db.expire(id).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
