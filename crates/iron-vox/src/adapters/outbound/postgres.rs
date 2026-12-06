use anyhow::Context;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

use crate::domain::{Alert, Topic};
use crate::dto::{NotificationChannel, NotificationDto, NotificationPreferenceDto};
use crate::ports::{Destinations, Preferences, Readiness};

#[derive(Clone)]
pub struct PostgresPreferences(pub(super) PgPool);

impl PostgresPreferences {
    pub async fn connect(options: PgConnectOptions) -> anyhow::Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        sqlx::migrate!().run(&pool).await?;
        Ok(Self(pool))
    }
}

impl Readiness for PostgresPreferences {
    async fn ready(&self) -> anyhow::Result<()> {
        sqlx::query("SELECT 1").execute(&self.0).await?;
        Ok(())
    }
}

impl Preferences for PostgresPreferences {
    async fn load(&self) -> anyhow::Result<Vec<NotificationPreferenceDto>> {
        let topics = Topic::ALL.map(Topic::as_str).to_vec();
        let rows: Vec<(NotificationChannel, String, bool)> = sqlx::query_as(
            "SELECT channel, topic, enabled FROM notification_preferences
             ORDER BY channel, array_position($1, topic)",
        )
        .bind(topics)
        .fetch_all(&self.0)
        .await?;
        rows.into_iter()
            .map(|(channel, topic, enabled)| {
                Ok(NotificationPreferenceDto {
                    kind: Topic::ALL
                        .into_iter()
                        .find(|known| known.as_str() == topic)
                        .with_context(|| format!("unknown notification topic {topic}"))?,
                    channel,
                    enabled,
                })
            })
            .collect()
    }

    async fn set(
        &self,
        kind: Topic,
        channel: NotificationChannel,
        enabled: bool,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE notification_preferences SET enabled = $1
             WHERE channel = $2 AND topic = $3 RETURNING channel",
        )
        .bind(enabled)
        .bind(channel)
        .bind(kind.as_str())
        .fetch_one(&self.0)
        .await?;
        Ok(())
    }
}

impl Destinations for PostgresPreferences {
    async fn targets(&self, alert: Alert) -> anyhow::Result<Vec<NotificationDto>> {
        let rows: Vec<(NotificationChannel, Option<i64>)> = sqlx::query_as(
            "SELECT s.channel, p.id FROM notification_preferences s
             LEFT JOIN push_subscriptions p ON p.channel = s.channel
             WHERE s.topic = $1 AND s.enabled
               AND (s.channel IN ('email','sms') OR p.id IS NOT NULL)",
        )
        .bind(alert.notice.topic().as_str())
        .fetch_all(&self.0)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(channel, subscription_id)| NotificationDto::new(alert, channel, subscription_id))
            .collect())
    }
}

#[cfg(test)]
pub async fn isolated(schema: &str) -> anyhow::Result<PgConnectOptions> {
    use sqlx::Connection;

    let base: PgConnectOptions = std::env::var("IRON_VOX_TEST_DATABASE_URL")?.parse()?;
    let mut admin = sqlx::PgConnection::connect_with(&base).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP SCHEMA IF EXISTS {schema} CASCADE"
    )))
    .execute(&mut admin)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&mut admin)
        .await?;
    Ok(base.options([("search_path", schema)]))
}
