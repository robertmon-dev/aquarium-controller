use super::postgres::PostgresPreferences;
use crate::dto::{NotificationChannel, PushSubscription};

impl PostgresPreferences {
    pub async fn register(&self, sub: &PushSubscription) -> anyhow::Result<()> {
        let (channel, endpoint) = sub.identity();
        let keys = match sub {
            PushSubscription::MobilePush { .. } => (None, None),
            PushSubscription::WebPush { p256dh, auth, .. } => (Some(p256dh), Some(auth)),
        };
        sqlx::query("INSERT INTO push_subscriptions(channel,endpoint,p256dh,auth) VALUES ($1,$2,$3,$4)
            ON CONFLICT (channel,endpoint) DO UPDATE SET p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth")
            .bind(channel).bind(endpoint).bind(keys.0).bind(keys.1).execute(&self.0).await?;
        Ok(())
    }

    pub async fn unregister(&self, sub: &PushSubscription) -> anyhow::Result<()> {
        let (channel, endpoint) = sub.identity();
        sqlx::query("DELETE FROM push_subscriptions WHERE channel = $1 AND endpoint = $2")
            .bind(channel)
            .bind(endpoint)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    pub async fn subscription(
        &self,
        channel: NotificationChannel,
        id: i64,
    ) -> anyhow::Result<Option<PushSubscription>> {
        let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT endpoint,p256dh,auth FROM push_subscriptions WHERE id=$1 AND channel=$2",
        )
        .bind(id)
        .bind(channel)
        .fetch_optional(&self.0)
        .await?;
        match (channel, row) {
            (_, None) => Ok(None),
            (NotificationChannel::MobilePush, Some((token, _, _))) => {
                Ok(Some(PushSubscription::MobilePush { token }))
            }
            (NotificationChannel::WebPush, Some((endpoint, Some(p256dh), Some(auth)))) => {
                Ok(Some(PushSubscription::WebPush {
                    endpoint,
                    p256dh,
                    auth,
                }))
            }
            _ => anyhow::bail!("invalid subscription record"),
        }
    }

    pub async fn expire(&self, id: i64) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM push_subscriptions WHERE id = $1")
            .bind(id)
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
