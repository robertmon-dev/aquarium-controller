use std::time::Duration;

use super::postgres::PostgresPreferences;
use crate::ports::SnapshotStore;

impl SnapshotStore for PostgresPreferences {
    async fn save(&self, payload: &str) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO telemetry_snapshots (payload) VALUES ($1::jsonb)")
            .bind(payload)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    async fn prune(&self, older_than: Duration) -> anyhow::Result<()> {
        sqlx::query(
            "DELETE FROM telemetry_snapshots WHERE observed_at < now() - make_interval(secs => $1)",
        )
        .bind(older_than.as_secs_f64())
        .execute(&self.0)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
impl PostgresPreferences {
    pub async fn count_snapshots(&self) -> anyhow::Result<i64> {
        let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM telemetry_snapshots")
            .fetch_one(&self.0)
            .await?;
        Ok(count)
    }
}
