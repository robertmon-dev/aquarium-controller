use std::time::{Duration, UNIX_EPOCH};

use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::net::TcpListener;

use super::*;
use crate::adapters::outbound::postgres::{isolated, PostgresPreferences};
use crate::domain::{Alert, Notice, Occurrence, Subject};
use crate::ports::History;

const T: u64 = 1_700_000_000;

fn plain(notice: Notice) -> Occurrence {
    Occurrence::from(Alert::from(notice))
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn incidents_are_listed_and_move_between_statuses() -> anyhow::Result<()> {
    let history = PostgresPreferences::connect(isolated("incidents_http").await?).await?;
    let at = |offset: u64| UNIX_EPOCH + Duration::from_secs(T + offset);
    history.record(plain(Notice::LeakDetected), at(0)).await?;
    history
        .record(plain(Notice::TelemetryMissing), at(5))
        .await?;
    let warm = Alert {
        notice: Notice::TemperatureHigh,
        celsius: Some(30.5),
        subject: None,
        debug: false,
    };
    history.record(Occurrence::from(warm), at(10)).await?;
    history
        .record(plain(Notice::TelemetryRestored), at(15))
        .await?;
    history.record(plain(Notice::LeakCleared), at(20)).await?;
    let tripped = Alert {
        debug: true,
        subject: Subject::new("sump_max"),
        ..Alert::from(Notice::FloatTripped)
    };
    history.record(Occurrence::from(tripped), at(30)).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}/iron-vox/incidents", listener.local_addr()?);
    let api = router(history, "inbox-test".into());
    let server = tokio::spawn(async move { axum::serve(listener, api).await });
    let client = Client::new();
    let list = || async {
        let response = client.get(&base).send().await?.error_for_status()?;
        anyhow::Ok(response.json::<Value>().await?)
    };

    let before = list().await?;
    assert_eq!(before["unread"], 4);
    assert_eq!(before["active"][0]["kind"], "float_tripped");
    assert_eq!(before["active"][0]["subject"], "sump_max");
    assert_eq!(before["active"][0]["severity"], "critical");
    assert_eq!(before["active"][0]["run_mode"], "debug");
    assert_eq!(before["active"][1]["kind"], "temperature_high");
    assert_eq!(before["active"][1]["peak_celsius"], 30.5);
    assert_eq!(before["active"][1]["ended_at_epoch_s"], Value::Null);
    assert_eq!(before["history"][0]["kind"], "leak");
    assert_eq!(before["history"][0]["started_at_epoch_s"], T);
    assert_eq!(before["history"][0]["ended_at_epoch_s"], T + 20);
    assert_eq!(before["history"][0]["end_known"], true);
    assert_eq!(before["history"][1]["kind"], "telemetry_missing");
    assert_eq!(before["history"].as_array().unwrap().len(), 2);
    let limited: Value = client
        .get(format!("{base}?limit=1"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(limited["history"].as_array().unwrap().len(), 1);
    assert_eq!(limited["history"][0]["kind"], "leak");
    let leak = format!("{base}/{}", before["history"][0]["id"]);
    let read = json!({"status": "read"});
    assert_eq!(
        client.patch(&leak).json(&read).send().await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let marked: Value = client
        .patch(&leak)
        .bearer_auth("inbox-test")
        .json(&read)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(marked["status"], "read");
    assert_eq!(marked["kind"], "leak");
    assert_eq!(
        client
            .patch(&leak)
            .bearer_auth("inbox-test")
            .json(&json!({"status": "seen"}))
            .send()
            .await?
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        client
            .patch(format!("{base}/999999"))
            .bearer_auth("inbox-test")
            .json(&read)
            .send()
            .await?
            .status(),
        StatusCode::NOT_FOUND
    );
    let all: Value = client
        .post(format!("{base}/read-all"))
        .bearer_auth("inbox-test")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(all["updated"], 3);
    let archive = json!({"status": "archived"});
    let missing = format!("{base}/{}", before["history"][1]["id"]);
    let warm = format!("{base}/{}", before["active"][1]["id"]);
    for target in [&leak, &missing, &warm] {
        client
            .patch(target)
            .bearer_auth("inbox-test")
            .json(&archive)
            .send()
            .await?
            .error_for_status()?;
    }
    let after = list().await?;
    assert_eq!(after["unread"], 0);
    assert_eq!(after["history"].as_array().unwrap().len(), 0);
    assert_eq!(after["active"].as_array().unwrap().len(), 2);
    server.abort();
    Ok(())
}
