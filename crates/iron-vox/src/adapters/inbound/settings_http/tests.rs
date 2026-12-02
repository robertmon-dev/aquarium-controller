use std::sync::Mutex;
use std::time::SystemTime;

use reqwest::Client;
use serde_json::{json, Value};
use sqlx::postgres::PgConnectOptions;
use tokio::net::TcpListener;

use super::*;
use crate::adapters::outbound::postgres::PostgresPreferences;
use crate::application::SelectedNotifications;
use crate::domain::{Notice, Topic};
use crate::dto::{NotificationChannel, NotificationDto};
use crate::ports::SnapshotStore;
use crate::ports::Waiting;
use crate::ports::{JobQueue, Notifications};

#[derive(Default)]
struct Recorded(Mutex<Vec<Notice>>);

impl JobQueue for Recorded {
    async fn enqueue(&self, jobs: Vec<NotificationDto>) -> anyhow::Result<()> {
        self.0
            .lock()
            .unwrap()
            .extend(jobs.into_iter().map(|job| job.kind));
        Ok(())
    }
}

fn waiting(notice: Notice) -> Waiting {
    Waiting {
        id: 0,
        alert: notice.into(),
        raised: SystemTime::now(),
    }
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn saved_preferences_control_which_notifications_reach_the_queue() -> anyhow::Result<()> {
    let options: PgConnectOptions = std::env::var("IRON_VOX_TEST_DATABASE_URL")?.parse()?;
    let preferences = PostgresPreferences::connect(options.clone()).await?;
    preferences
        .set(Topic::TelemetryMissing, NotificationChannel::Email, true)
        .await?;
    preferences
        .set(Topic::TelemetryRestored, NotificationChannel::Email, true)
        .await?;
    let available = Availability {
        email: true,
        ..Availability::default()
    };
    let api = router(preferences, "settings-test".into(), available);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!(
        "http://{}/iron-vox/settings/notifications",
        listener.local_addr()?
    );
    let server = tokio::spawn(async move { axum::serve(listener, api).await });
    let client = Client::new();
    let patch = json!({"kind":"telemetry_missing", "channel":"email", "enabled":false});
    assert_eq!(
        client.patch(&url).json(&patch).send().await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let defaults: Value = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let expected: Vec<Value> = ["email", "mobile_push", "sms", "web_push"]
        .into_iter()
        .flat_map(|channel| {
            Topic::ALL.map(|topic| {
                json!({
                    "kind": topic.as_str(),
                    "channel": channel,
                    "enabled": channel != "sms",
                    "available": channel == "email",
                })
            })
        })
        .collect();
    assert_eq!(defaults, Value::Array(expected));
    let write = client.patch(&url).bearer_auth("settings-test");
    let invalid = json!({"kind":"typo","channel":"email","enabled":false});
    assert_eq!(
        write
            .try_clone()
            .unwrap()
            .json(&invalid)
            .send()
            .await?
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let saved: Value = write
        .json(&patch)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(saved, patch);
    let listed: Value = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(
        &listed.as_array().unwrap()[..2],
        json!([
            {"kind":"telemetry_missing","channel":"email","enabled":false,"available":true},
            {"kind":"telemetry_restored","channel":"email","enabled":true,"available":true}
        ])
        .as_array()
        .unwrap()
    );

    let next_process = SelectedNotifications {
        preferences: PostgresPreferences::connect(options).await?,
        available,
        queue: Recorded::default(),
    };
    next_process
        .publish(waiting(Notice::TelemetryMissing))
        .await?;
    next_process
        .publish(waiting(Notice::TelemetryRestored))
        .await?;
    next_process.publish(waiting(Notice::LeakDetected)).await?;
    assert_eq!(
        *next_process.queue.0.lock().unwrap(),
        [Notice::TelemetryRestored, Notice::LeakDetected]
    );
    let store = next_process.preferences;
    store.save(r#"{"leak_detected":false}"#).await?;
    store.prune(std::time::Duration::from_secs(3600)).await?;
    assert_eq!(store.count_snapshots().await?, 1);
    store.prune(std::time::Duration::ZERO).await?;
    assert_eq!(store.count_snapshots().await?, 0);
    server.abort();
    Ok(())
}
