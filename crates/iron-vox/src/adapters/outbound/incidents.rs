use anyhow::{Context, Result};
use serde_json::Value;

use super::history::kind_from;
use super::postgres::PostgresPreferences;
use crate::domain::{Severity, Subject};
use crate::dto::inbox::{IncidentDto, IncidentsDto, NotificationStatus, RunMode};
use crate::ports::Inbox;

const COLUMNS: &str = "id, kind, subject, severity, run_mode,
    extract(epoch FROM started_at)::bigint, extract(epoch FROM ended_at)::bigint, end_known,
    peak_celsius, extract(epoch FROM last_reading_at)::bigint, last_celsius, status";

type Row = (
    i64,
    String,
    Option<String>,
    String,
    String,
    i64,
    Option<i64>,
    bool,
    Option<f32>,
    Option<i64>,
    Option<f32>,
    NotificationStatus,
);

impl Inbox for PostgresPreferences {
    async fn list(&self, limit: i64) -> Result<IncidentsDto> {
        let active: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM incidents
             WHERE ended_at IS NULL ORDER BY started_at DESC"
        )))
        .fetch_all(&self.0)
        .await?;
        let history: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM incidents
             WHERE ended_at IS NOT NULL AND status <> 'archived'
             ORDER BY ended_at DESC, id DESC LIMIT $1"
        )))
        .bind(limit)
        .fetch_all(&self.0)
        .await?;
        let (unread,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM incidents WHERE status = 'unread'")
                .fetch_one(&self.0)
                .await?;
        Ok(IncidentsDto {
            unread,
            active: decodable(active),
            history: decodable(history),
        })
    }

    async fn mark(&self, id: i64, status: NotificationStatus) -> Result<Option<IncidentDto>> {
        let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "UPDATE incidents SET status = $2, status_changed_at = now() WHERE id = $1
             RETURNING {COLUMNS}"
        )))
        .bind(id)
        .bind(status)
        .fetch_optional(&self.0)
        .await?;
        row.map(incident).transpose()
    }

    async fn read_all(&self) -> Result<u64> {
        let done = sqlx::query(
            "UPDATE incidents SET status = 'read', status_changed_at = now()
             WHERE status = 'unread'",
        )
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected())
    }
}

fn decodable(rows: Vec<Row>) -> Vec<IncidentDto> {
    rows.into_iter()
        .filter_map(|row| {
            let id = row.0;
            incident(row)
                .inspect_err(|error| eprintln!("Iron Vox: skipping incident {id}: {error:#}"))
                .ok()
        })
        .collect()
}

fn incident(
    (
        id,
        kind,
        subject,
        severity,
        run_mode,
        started,
        ended,
        end_known,
        peak,
        last_at,
        last_c,
        status,
    ): Row,
) -> Result<IncidentDto> {
    Ok(IncidentDto {
        id,
        kind: kind_from(kind)?,
        subject: subject.as_deref().and_then(Subject::new),
        severity: serde_json::from_value::<Severity>(Value::String(severity))
            .context("unknown incident severity")?,
        run_mode: RunMode::from_debug(run_mode == RunMode::Debug.as_str()),
        started_at_epoch_s: started,
        ended_at_epoch_s: ended,
        end_known,
        peak_celsius: peak,
        last_reading_at_epoch_s: last_at,
        last_celsius: last_c,
        status,
    })
}

#[cfg(test)]
mod tests;
