use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::Value;
use sqlx::PgConnection;

use super::postgres::PostgresPreferences;
use crate::domain::{
    Alert, Boot, Effect, IncidentKey, IncidentKind, LastReading, Notice, Occurrence, OpenIncident,
    Subject,
};
use crate::dto::inbox::RunMode;
use crate::ports::{History, Waiting};

type WaitingRow = (i64, f64, String, Option<f32>, Option<String>, String);
type OpenRow = (String, Option<String>, f64, Option<f32>);

impl History for PostgresPreferences {
    async fn record(&self, occurrence: Occurrence, at: SystemTime) -> Result<()> {
        let at = epoch(at)?;
        match occurrence {
            Occurrence::Raised { alert, last } => self.raise(alert, last, at).await,
            Occurrence::Booted(boot) => self.booted(boot, at).await,
            Occurrence::Ended(key) => self.end(key, at).await,
            Occurrence::Peak(key, celsius) => self.peak(key, celsius).await,
        }
    }

    async fn open_incidents(&self) -> Result<Vec<OpenIncident>> {
        let rows: Vec<OpenRow> = sqlx::query_as(
            "SELECT kind, subject, extract(epoch FROM now() - started_at)::double precision,
             peak_celsius FROM incidents WHERE ended_at IS NULL",
        )
        .fetch_all(&self.0)
        .await?;
        let mut open = Vec::with_capacity(rows.len());
        for (kind, subject, elapsed_s, peak) in rows {
            let Ok(known) = kind_from(kind.clone()) else {
                eprintln!("Iron Vox: skipping open incident of unknown kind {kind}");
                continue;
            };
            open.push(OpenIncident {
                key: IncidentKey {
                    kind: known,
                    subject: subject.as_deref().and_then(Subject::new),
                },
                elapsed: Duration::try_from_secs_f64(elapsed_s.max(0.0))?,
                peak,
            });
        }
        Ok(open)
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

impl PostgresPreferences {
    async fn raise(&self, alert: Alert, last: Option<LastReading>, at: f64) -> Result<()> {
        let mut tx = self.0.begin().await?;
        raise_in(&mut tx, alert, last, at).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn booted(&self, boot: Boot, at: f64) -> Result<()> {
        let mut tx = self.0.begin().await?;
        let inserted = sqlx::query(
            "INSERT INTO device_boots (boot_id, unexpected, cause, seen_at)
             VALUES ($1, $2, $3, to_timestamp($4)) ON CONFLICT (boot_id) DO NOTHING",
        )
        .bind(i64::from(boot.id))
        .bind(boot.unexpected)
        .bind(boot.cause.as_ref().map(Subject::as_str))
        .bind(at)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        if let Some(alert) = boot.alert().filter(|_| inserted) {
            raise_in(&mut tx, alert, None, at).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn end(&self, key: IncidentKey, at: f64) -> Result<()> {
        sqlx::query(
            "UPDATE incidents SET ended_at = to_timestamp($3)
             WHERE kind = $1 AND subject IS NOT DISTINCT FROM $2 AND ended_at IS NULL",
        )
        .bind(key.kind.as_str())
        .bind(key.subject.as_ref().map(Subject::as_str))
        .bind(at)
        .execute(&self.0)
        .await?;
        Ok(())
    }

    async fn peak(&self, key: IncidentKey, celsius: f32) -> Result<()> {
        sqlx::query(
            "UPDATE incidents SET peak_celsius = CASE
                 WHEN kind = 'temperature_low' THEN least(coalesce(peak_celsius, $3), $3)
                 ELSE greatest(coalesce(peak_celsius, $3), $3)
             END
             WHERE kind = $1 AND subject IS NOT DISTINCT FROM $2 AND ended_at IS NULL",
        )
        .bind(key.kind.as_str())
        .bind(key.subject.as_ref().map(Subject::as_str))
        .bind(celsius)
        .execute(&self.0)
        .await?;
        Ok(())
    }
}

async fn raise_in(
    tx: &mut PgConnection,
    alert: Alert,
    last: Option<LastReading>,
    at: f64,
) -> Result<()> {
    let incident = match alert.notice.effect(alert.subject) {
        Effect::Open(key) => Some(open(tx, key, alert, last, at).await?),
        Effect::Momentary(key) => Some(momentary(tx, key, alert, at).await?),
        Effect::Close(kinds) => close(tx, kinds, at).await?,
        Effect::End(key) => close_one(tx, key, at).await?,
        Effect::Attach(kind) => attached(tx, kind).await?,
        Effect::None => None,
    };
    let kind = serde_json::to_value(alert.notice)?;
    let kind = kind.as_str().context("notice has no name")?;
    sqlx::query(
        "INSERT INTO notifications (created_at, kind, celsius, subject, run_mode, incident_id)
         VALUES (to_timestamp($1), $2, $3, $4, $5, $6)",
    )
    .bind(at)
    .bind(kind)
    .bind(alert.celsius)
    .bind(alert.subject.as_ref().map(Subject::as_str))
    .bind(RunMode::from_debug(alert.debug).as_str())
    .bind(incident)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn momentary(tx: &mut PgConnection, key: IncidentKey, alert: Alert, at: f64) -> Result<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO incidents (kind, subject, severity, run_mode, started_at, ended_at)
         VALUES ($1, $2, $3, $4, to_timestamp($5), to_timestamp($5)) RETURNING id",
    )
    .bind(key.kind.as_str())
    .bind(key.subject.as_ref().map(Subject::as_str))
    .bind(key.kind.severity().as_str())
    .bind(RunMode::from_debug(alert.debug).as_str())
    .bind(at)
    .fetch_one(&mut *tx)
    .await?;
    Ok(id)
}

async fn open(
    tx: &mut PgConnection,
    key: IncidentKey,
    alert: Alert,
    last: Option<LastReading>,
    at: f64,
) -> Result<i64> {
    let kind = key.kind.as_str();
    let subject = key.subject.as_ref().map(Subject::as_str);
    let last_at = last.map(|last| epoch(last.at)).transpose()?;
    let peak = alert.celsius.filter(|_| key.kind.tracks_peak());
    sqlx::query(
        "INSERT INTO incidents (kind, subject, severity, run_mode, started_at, peak_celsius,
                                last_reading_at, last_celsius)
         VALUES ($1, $2, $3, $4, to_timestamp($5), $6, to_timestamp($7), $8)
         ON CONFLICT (kind, subject) WHERE ended_at IS NULL DO NOTHING",
    )
    .bind(kind)
    .bind(subject)
    .bind(key.kind.severity().as_str())
    .bind(RunMode::from_debug(alert.debug).as_str())
    .bind(at)
    .bind(peak)
    .bind(last_at)
    .bind(last.and_then(|last| last.celsius))
    .execute(&mut *tx)
    .await?;
    let (id,): (i64,) = sqlx::query_as(
        "SELECT id FROM incidents
         WHERE kind = $1 AND subject IS NOT DISTINCT FROM $2 AND ended_at IS NULL",
    )
    .bind(kind)
    .bind(subject)
    .fetch_one(&mut *tx)
    .await?;
    Ok(id)
}

async fn close(tx: &mut PgConnection, kinds: &[IncidentKind], at: f64) -> Result<Option<i64>> {
    let kinds = kinds.iter().map(|kind| kind.as_str()).collect::<Vec<_>>();
    let closed: Option<(i64,)> = sqlx::query_as(
        "WITH closed AS (
             UPDATE incidents SET ended_at = to_timestamp($2)
             WHERE kind = ANY($1) AND ended_at IS NULL RETURNING id, started_at
         )
         SELECT id FROM closed ORDER BY started_at, id LIMIT 1",
    )
    .bind(&kinds)
    .bind(at)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(closed.map(|(id,)| id))
}

async fn close_one(tx: &mut PgConnection, key: IncidentKey, at: f64) -> Result<Option<i64>> {
    let closed: Option<(i64,)> = sqlx::query_as(
        "WITH closed AS (
             UPDATE incidents SET ended_at = to_timestamp($3)
             WHERE kind = $1 AND subject IS NOT DISTINCT FROM $2 AND ended_at IS NULL
             RETURNING id, started_at
         )
         SELECT id FROM closed ORDER BY started_at, id LIMIT 1",
    )
    .bind(key.kind.as_str())
    .bind(key.subject.as_ref().map(Subject::as_str))
    .bind(at)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(closed.map(|(id,)| id))
}

async fn attached(tx: &mut PgConnection, kind: IncidentKind) -> Result<Option<i64>> {
    let row: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM incidents WHERE kind = $1 AND ended_at IS NULL")
            .bind(kind.as_str())
            .fetch_optional(&mut *tx)
            .await?;
    Ok(row.map(|(id,)| id))
}

fn epoch(at: SystemTime) -> Result<f64> {
    Ok(at.duration_since(UNIX_EPOCH)?.as_secs_f64())
}

pub(super) fn kind_from(kind: String) -> Result<IncidentKind> {
    serde_json::from_value(Value::String(kind)).context("unknown incident kind")
}

fn notice(kind: String) -> Result<Notice> {
    serde_json::from_value(Value::String(kind)).context("unknown notification kind in history")
}
