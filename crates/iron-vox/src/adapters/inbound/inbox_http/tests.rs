use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use sqlx::postgres::PgConnectOptions;
use tokio::net::TcpListener;

use super::*;
use crate::adapters::outbound::postgres::PostgresPreferences;
use crate::domain::{Alert, Notice, Subject};
use crate::ports::History;

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn alerts_are_listed_and_move_between_statuses() -> anyhow::Result<()> {
    let options: PgConnectOptions = std::env::var("IRON_VOX_TEST_DATABASE_URL")?.parse()?;
    let history = PostgresPreferences::connect(options).await?;
    let raised = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    history.record(Notice::LeakDetected.into(), raised).await?;
    history
        .record(
            Alert {
                notice: Notice::TemperatureHigh,
                celsius: Some(30.5),
                subject: Subject::new("tank"),
            },
            SystemTime::now(),
        )
        .await?;
    let first = history.waiting().await?.context("nothing waiting")?;
    assert_eq!(first.alert.notice, Notice::LeakDetected);
    assert_eq!(first.raised, raised);
    history.queued(first.id).await?;
    let second = history.waiting().await?.context("nothing waiting")?;
    assert_eq!(second.alert.celsius, Some(30.5));
    assert_eq!(second.alert.subject, Subject::new("tank"));
    history.queued(second.id).await?;
    assert!(history.waiting().await?.is_none());
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}/iron-vox/notifications", listener.local_addr()?);
    let api = router(history, "inbox-test".into());
    let server = tokio::spawn(async move { axum::serve(listener, api).await });
    let client = Client::new();
    let list = || async {
        let response = client.get(&base).send().await?.error_for_status()?;
        anyhow::Ok(response.json::<Value>().await?)
    };

    let before = list().await?;
    assert_eq!(before["unread"], 2);
    assert_eq!(before["items"][0]["kind"], "temperature_high");
    assert_eq!(before["items"][0]["celsius"], 30.5);
    assert_eq!(before["items"][0]["subject"], "tank");
    assert_eq!(before["items"][1]["status"], "unread");
    assert_eq!(before["items"][1]["created_at_epoch_s"], 1_700_000_000);
    let newest = format!("{base}/{}", before["items"][0]["id"]);
    let read = json!({"status": "read"});
    assert_eq!(
        client.patch(&newest).json(&read).send().await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let marked: Value = client
        .patch(&newest)
        .bearer_auth("inbox-test")
        .json(&read)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(marked["status"], "read");
    for (url, body, expected) in [
        (format!("{base}/999999"), read, StatusCode::NOT_FOUND),
        (
            newest.clone(),
            json!({"status": "seen"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let response = client
            .patch(url)
            .bearer_auth("inbox-test")
            .json(&body)
            .send()
            .await?;
        assert_eq!(response.status(), expected);
    }
    let all: Value = client
        .post(format!("{base}/read-all"))
        .bearer_auth("inbox-test")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(all["updated"], 1);
    client
        .patch(&newest)
        .bearer_auth("inbox-test")
        .json(&json!({"status": "archived"}))
        .send()
        .await?
        .error_for_status()?;
    let after = list().await?;
    assert_eq!(after["unread"], 0);
    assert_eq!(after["items"].as_array().unwrap().len(), 1);
    server.abort();
    Ok(())
}
