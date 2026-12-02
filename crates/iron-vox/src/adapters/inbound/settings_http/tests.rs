use std::sync::Mutex;

use reqwest::Client;
use serde_json::{json, Value};
use sqlx::postgres::PgConnectOptions;
use tokio::net::TcpListener;

use super::*;
use crate::adapters::outbound::postgres::PostgresPreferences;
use crate::application::SelectedNotifications;
use crate::domain::Notice;
use crate::dto::{NotificationChannel, NotificationDto};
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

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn saved_preferences_control_which_notifications_reach_the_queue() -> anyhow::Result<()> {
    let options: PgConnectOptions = std::env::var("IRON_VOX_TEST_DATABASE_URL")?.parse()?;
    let preferences = PostgresPreferences::connect(options.clone()).await?;
    preferences
        .set(Notice::TelemetryMissing, NotificationChannel::Email, true)
        .await?;
    preferences
        .set(Notice::TelemetryRestored, NotificationChannel::Email, true)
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
    assert_eq!(
        defaults,
        json!([
            {"kind":"telemetry_missing","channel":"email","enabled":true,"available":true},
            {"kind":"telemetry_restored","channel":"email","enabled":true,"available":true},
            {"kind":"telemetry_missing","channel":"mobile_push","enabled":true,"available":false},
            {"kind":"telemetry_restored","channel":"mobile_push","enabled":true,"available":false},
            {"kind":"telemetry_missing","channel":"sms","enabled":false,"available":false},
            {"kind":"telemetry_restored","channel":"sms","enabled":false,"available":false},
            {"kind":"telemetry_missing","channel":"web_push","enabled":true,"available":false},
            {"kind":"telemetry_restored","channel":"web_push","enabled":true,"available":false}
        ])
    );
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
    next_process.publish(Notice::TelemetryMissing).await?;
    next_process.publish(Notice::TelemetryRestored).await?;
    assert_eq!(
        *next_process.queue.0.lock().unwrap(),
        [Notice::TelemetryRestored]
    );
    server.abort();
    Ok(())
}
