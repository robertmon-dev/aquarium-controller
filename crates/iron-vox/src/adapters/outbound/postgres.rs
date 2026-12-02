use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

use crate::domain::Notice;
use crate::dto::{NotificationChannel, NotificationDto, NotificationPreferenceDto};
use crate::ports::{Destinations, Preferences};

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

impl Preferences for PostgresPreferences {
    async fn load(&self) -> anyhow::Result<Vec<NotificationPreferenceDto>> {
        let rows: Vec<(NotificationChannel,bool,bool)> = sqlx::query_as(
            "SELECT channel, telemetry_missing, telemetry_restored FROM notification_settings ORDER BY channel",
        ).fetch_all(&self.0).await?;
        Ok(rows
            .into_iter()
            .flat_map(|(channel, missing, restored)| {
                [
                    NotificationPreferenceDto {
                        channel,
                        kind: Notice::TelemetryMissing,
                        enabled: missing,
                    },
                    NotificationPreferenceDto {
                        channel,
                        kind: Notice::TelemetryRestored,
                        enabled: restored,
                    },
                ]
            })
            .collect())
    }

    async fn set(
        &self,
        kind: Notice,
        channel: NotificationChannel,
        enabled: bool,
    ) -> anyhow::Result<()> {
        let statement = match kind {
            Notice::TelemetryMissing => "UPDATE notification_settings SET telemetry_missing = $1 WHERE channel = $2 RETURNING channel",
            Notice::TelemetryRestored => "UPDATE notification_settings SET telemetry_restored = $1 WHERE channel = $2 RETURNING channel",
        };
        sqlx::query(statement)
            .bind(enabled)
            .bind(channel)
            .fetch_one(&self.0)
            .await?;
        Ok(())
    }
}

impl Destinations for PostgresPreferences {
    async fn targets(&self, kind: Notice) -> anyhow::Result<Vec<NotificationDto>> {
        let rows: Vec<(NotificationChannel, Option<i64>)> = sqlx::query_as(
            "SELECT s.channel, p.id FROM notification_settings s
             LEFT JOIN push_subscriptions p ON p.channel = s.channel
             WHERE (CASE WHEN $1 THEN s.telemetry_missing ELSE s.telemetry_restored END)
               AND (s.channel IN ('email','sms') OR p.id IS NOT NULL)",
        )
        .bind(kind == Notice::TelemetryMissing)
        .fetch_all(&self.0)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(channel, subscription_id)| NotificationDto {
                channel,
                subscription_id,
                kind,
            })
            .collect())
    }
}
