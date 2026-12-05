use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::Value;

use super::postgres::PostgresPreferences;
use crate::domain::{Alert, Notice, Subject};
use crate::dto::inbox::{InboxDto, InboxEntryDto, NotificationStatus, RunMode};
use crate::ports::{History, Inbox, Waiting};

type WaitingRow = (i64, f64, String, Option<f32>, Option<String>, String);

type Row = (
    i64,
    i64,
    String,
    Option<f32>,
    Option<String>,
    String,
    NotificationStatus,
);

impl History for PostgresPreferences {
    async fn record(&self, alert: Alert, raised: SystemTime) -> Result<()> {
        let raised = raised.duration_since(UNIX_EPOCH)?.as_secs_f64();
        let kind = serde_json::to_value(alert.notice)?;
        let kind = kind.as_str().context("notice has no name")?;
        sqlx::query(
            "INSERT INTO notifications (created_at, kind, celsius, subject, run_mode)
             VALUES (to_timestamp($1), $2, $3, $4, $5)",
        )
        .bind(raised)
        .bind(kind)
        .bind(alert.celsius)
        .bind(alert.subject.as_ref().map(Subject::as_str))
        .bind(RunMode::from_debug(alert.debug).as_str())
        .execute(&self.0)
        .await?;
        Ok(())
    }

    async fn waiting(&self) -> Result<Option<Waiting>> {
        let row: Option<WaitingRow> = sqlx::query_as(
            "SELECT id, extract(epoch FROM created_at)::double precision, kind, celsius, subject,
             run_mode FROM notifications WHERE queued_at IS NULL ORDER BY id LIMIT 1",
        )
        .fetch_optional(&self.0)
        .await?;
        row.map(|(id, raised_epoch_s, kind, celsius, subject, run_mode)| {
            Ok(Waiting {
                id,
                alert: Alert {
                    notice: notice(kind)?,
                    celsius,
                    subject: subject.as_deref().and_then(Subject::new),
                    debug: run_mode == RunMode::Debug.as_str(),
                },
                raised: UNIX_EPOCH + Duration::try_from_secs_f64(raised_epoch_s)?,
            })
        })
        .transpose()
    }

    async fn queued(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE notifications SET queued_at = now() WHERE id = $1")
            .bind(id)
            .execute(&self.0)
            .await?;
        Ok(())
    }
}

impl Inbox for PostgresPreferences {
    async fn list(&self, limit: i64) -> Result<InboxDto> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, extract(epoch FROM created_at)::bigint, kind, celsius, subject, run_mode, status
             FROM notifications WHERE status <> 'archived' ORDER BY id DESC LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.0)
        .await?;
        let (unread,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM notifications WHERE status = 'unread'")
                .fetch_one(&self.0)
                .await?;
        Ok(InboxDto {
            unread,
            items: rows.into_iter().map(entry).collect::<Result<_>>()?,
        })
    }

    async fn mark(&self, id: i64, status: NotificationStatus) -> Result<Option<InboxEntryDto>> {
        let row: Option<Row> = sqlx::query_as(
            "UPDATE notifications SET status = $2, status_changed_at = now() WHERE id = $1
             RETURNING id, extract(epoch FROM created_at)::bigint, kind, celsius, subject, run_mode, status",
        )
        .bind(id)
        .bind(status)
        .fetch_optional(&self.0)
        .await?;
        row.map(entry).transpose()
    }

    async fn read_all(&self) -> Result<u64> {
        let done = sqlx::query(
            "UPDATE notifications SET status = 'read', status_changed_at = now()
             WHERE status = 'unread'",
        )
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected())
    }
}

fn entry(
    (id, created_at_epoch_s, kind, celsius, subject, run_mode, status): Row,
) -> Result<InboxEntryDto> {
    Ok(InboxEntryDto {
        id,
        created_at_epoch_s,
        kind: notice(kind)?,
        celsius,
        subject: subject.as_deref().and_then(Subject::new),
        run_mode: RunMode::from_debug(run_mode == RunMode::Debug.as_str()),
        status,
    })
}

fn notice(kind: String) -> Result<Notice> {
    serde_json::from_value(Value::String(kind)).context("unknown notification kind in history")
}
