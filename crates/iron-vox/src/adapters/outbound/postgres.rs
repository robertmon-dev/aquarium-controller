use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

use crate::domain::{Notice, NotificationSettings};
use crate::ports::Preferences;

#[derive(Clone)]
pub struct PostgresPreferences(PgPool);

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
    async fn load(&self) -> anyhow::Result<NotificationSettings> {
        let (telemetry_missing, telemetry_restored) = sqlx::query_as(
            "SELECT telemetry_missing, telemetry_restored FROM notification_settings WHERE singleton",
        ).fetch_one(&self.0).await?;
        Ok(NotificationSettings {
            telemetry_missing,
            telemetry_restored,
        })
    }

    async fn set(&self, kind: Notice, enabled: bool) -> anyhow::Result<()> {
        let statement = match kind {
            Notice::TelemetryMissing => "UPDATE notification_settings SET telemetry_missing = $1 WHERE singleton RETURNING singleton",
            Notice::TelemetryRestored => "UPDATE notification_settings SET telemetry_restored = $1 WHERE singleton RETURNING singleton",
        };
        sqlx::query(statement)
            .bind(enabled)
            .fetch_one(&self.0)
            .await?;
        Ok(())
    }
}
