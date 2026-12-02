use anyhow::{ensure, Context, Result};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use web_push::{
    request_builder, ContentEncoding, SubscriptionInfo, VapidSignatureBuilder,
    WebPushMessageBuilder,
};

use super::postgres::PostgresPreferences;
use crate::domain::Notice;
use crate::dto::{NotificationDto, PushSubscription};
use crate::ports::Delivery;

pub struct Push {
    pub client: Client,
    pub db: PostgresPreferences,
    pub expo_access_token: Option<String>,
    pub vapid_private_key: String,
    pub vapid_subject: String,
}

enum Outcome {
    Accepted,
    Expired,
}

impl Push {
    async fn mobile(&self, token: &str, notice: Notice) -> Result<Outcome> {
        let mut request = self.client.post("https://exp.host/--/api/v2/push/send")
            .json(&json!({"to":token,"title":"Iron Vox","body":notice.message(),"sound":"default","channelId":"aquarium","data":{"kind":notice}}));
        if let Some(key) = &self.expo_access_token {
            request = request.bearer_auth(key);
        }
        let response = request.send().await?.error_for_status()?;
        let reply: Value = response.json().await?;
        let ticket = &reply["data"];
        if ticket["details"]["error"] == "DeviceNotRegistered" {
            return Ok(Outcome::Expired);
        }
        ensure!(
            ticket["status"] == "ok" && ticket["id"].is_string(),
            "Expo did not accept the notification"
        );
        Ok(Outcome::Accepted)
    }

    async fn browser(&self, sub: SubscriptionInfo, notice: Notice) -> Result<Outcome> {
        let mut signature = VapidSignatureBuilder::from_base64(&self.vapid_private_key, &sub)?;
        ensure!(!self.vapid_subject.is_empty(), "VAPID_SUBJECT is missing");
        signature.add_claim("sub", self.vapid_subject.as_str());
        let payload =
            serde_json::to_vec(&json!({"title":"Iron Vox","body":notice.message(),"kind":notice}))?;
        let mut message = WebPushMessageBuilder::new(&sub);
        message.set_ttl(300);
        message.set_payload(ContentEncoding::Aes128Gcm, &payload);
        message.set_vapid_signature(signature.build()?);
        let (parts, ciphertext) =
            request_builder::build_request::<Vec<u8>>(message.build()?).into_parts();
        let mut request = self.client.post(&sub.endpoint).body(ciphertext);
        for (name, value) in &parts.headers {
            request = request.header(name.as_str(), value.as_bytes());
        }
        let status = request
            .send()
            .await
            .map_err(reqwest::Error::without_url)?
            .status();
        if matches!(status, StatusCode::NOT_FOUND | StatusCode::GONE) {
            return Ok(Outcome::Expired);
        }
        ensure!(status.is_success(), "Web Push returned HTTP {status}");
        Ok(Outcome::Accepted)
    }
}

impl Delivery for Push {
    async fn deliver(&self, job: NotificationDto) -> Result<()> {
        let id = job
            .subscription_id
            .context("missing push subscription id")?;
        let Some(sub) = self.db.subscription(job.channel, id).await? else {
            return Ok(());
        };
        let outcome = match sub {
            PushSubscription::MobilePush { token } => self.mobile(&token, job.kind).await?,
            PushSubscription::WebPush {
                endpoint,
                p256dh,
                auth,
            } => {
                self.browser(SubscriptionInfo::new(endpoint, p256dh, auth), job.kind)
                    .await?
            }
        };
        if matches!(outcome, Outcome::Expired) {
            self.db.expire(id).await?;
        }
        Ok(())
    }
}
