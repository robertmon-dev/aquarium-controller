use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use bullmq::options::RedisConnectionOptions;
use reqwest::Client;
use sqlx::postgres::PgConnectOptions;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::adapters::inbound::signed_writes::{require_signature, SignedWrites};
use crate::adapters::inbound::{health_http, inbox_http, polling, push_http, settings_http};
use crate::adapters::outbound::{
    device::Device, influx::Influx, job_queue::NotificationQueues, postgres::PostgresPreferences,
};
use crate::application::recording::{RecordedDevice, Retention};
use crate::application::{Observer, SelectedNotifications};
use crate::ports::{Notifications, TelemetrySource};
use crate::settings::{
    DeviceSettings, InfluxSettings, MonitorSettings, ObserverSettings, SourceSettings,
};

const DEVICE_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn run(
    settings: ObserverSettings,
    client: Client,
    stop: CancellationToken,
) -> Result<()> {
    let redis = RedisConnectionOptions::new().url(settings.redis_url.expose().to_owned());
    let connected = stop
        .run_until_cancelled(async {
            let preferences = PostgresPreferences::connect(PgConnectOptions::new()).await?;
            let listener = TcpListener::bind(settings.api.listen).await?;
            anyhow::Ok((preferences, listener))
        })
        .await;
    let Some(connected) = connected else {
        return Ok(());
    };
    let (preferences, listener) = connected?;
    let writes = SignedWrites::new(settings.api.token.expose().to_owned());
    let api = settings_http::router(preferences.clone(), settings.available)
        .merge(health_http::router(preferences.clone()))
        .merge(inbox_http::router(preferences.clone()))
        .merge(push_http::router(
            preferences.clone(),
            settings.api.vapid_public_key,
        ))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&writes),
            require_signature,
        ))
        .merge(writes.clock_router());
    let notifications = SelectedNotifications {
        preferences: preferences.clone(),
        available: settings.available,
        queue: NotificationQueues::new(redis, settings.delivery_attempts),
    };
    let http = axum::serve(listener, api).with_graceful_shutdown(stop.clone().cancelled_owned());
    let monitor = settings.monitor;
    let observe = async {
        match settings.source {
            SourceSettings::Influx(source) => {
                let window = monitor.thresholds.outage_after;
                watch(influx(source, client, window), notifications, monitor, stop).await;
            }
            SourceSettings::Device(source) => {
                watch(device(source, preferences)?, notifications, monitor, stop).await;
            }
        }
        anyhow::Ok(())
    };
    let (result, observed) = tokio::join!(async { http.await }, observe);
    observed?;
    Ok(result?)
}

async fn watch(
    source: impl TelemetrySource,
    notifications: impl Notifications + Sync,
    monitor: MonitorSettings,
    stop: CancellationToken,
) {
    let observer = Observer::new(monitor.thresholds, monitor.alarms);
    polling::run(source, notifications, observer, monitor.poll_interval, stop).await;
}

fn influx(settings: InfluxSettings, client: Client, window: Duration) -> Influx {
    Influx {
        client,
        endpoint: settings.endpoint,
        org: settings.org,
        bucket: settings.bucket,
        token: settings.token.expose().to_owned(),
        window,
    }
}

fn device(
    settings: DeviceSettings,
    store: PostgresPreferences,
) -> Result<RecordedDevice<Device, PostgresPreferences>> {
    let client = Client::builder()
        .timeout(DEVICE_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .pool_max_idle_per_host(0)
        .build()?;
    let feed = Device::new(
        client,
        settings.endpoint,
        settings.token.expose().to_owned(),
    );
    let retention = Retention {
        every: settings.snapshot_every,
        keep: settings.snapshot_keep,
    };
    Ok(RecordedDevice::new(feed, store, retention))
}
