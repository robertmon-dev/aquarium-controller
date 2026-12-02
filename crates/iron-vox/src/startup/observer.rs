use anyhow::Result;
use bullmq::options::RedisConnectionOptions;
use reqwest::Client;
use sqlx::postgres::PgConnectOptions;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::adapters::inbound::{polling, push_http, settings_http};
use crate::adapters::outbound::{
    influx::Influx, job_queue::NotificationQueues, postgres::PostgresPreferences,
};
use crate::application::{Observer, SelectedNotifications};
use crate::settings::ObserverSettings;

pub async fn run(
    settings: ObserverSettings,
    client: Client,
    stop: CancellationToken,
) -> Result<()> {
    let redis = RedisConnectionOptions::new().url(settings.redis_url.expose().to_owned());
    let influx = Influx {
        client,
        endpoint: settings.influx.endpoint,
        org: settings.influx.org,
        bucket: settings.influx.bucket,
        token: settings.influx.token.expose().to_owned(),
        window: settings.monitor.thresholds.outage_after,
    };
    let connected = stop
        .run_until_cancelled(async {
            let preferences = PostgresPreferences::connect(PgConnectOptions::new()).await?;
            let queue = NotificationQueues::connect(redis, settings.delivery_attempts).await?;
            let listener = TcpListener::bind(settings.api.listen).await?;
            anyhow::Ok((preferences, queue, listener))
        })
        .await;
    let Some(connected) = connected else {
        return Ok(());
    };
    let (preferences, queue, listener) = connected?;
    let token = settings.api.token.expose().to_owned();
    let api = settings_http::router(preferences.clone(), token.clone(), settings.available).merge(
        push_http::router(preferences.clone(), token, settings.api.vapid_public_key),
    );
    let notifications = SelectedNotifications {
        preferences,
        available: settings.available,
        queue,
    };
    let http = axum::serve(listener, api).with_graceful_shutdown(stop.clone().cancelled_owned());
    let (result, ()) = tokio::join!(
        async { http.await },
        polling::run(
            influx,
            notifications,
            Observer::new(settings.monitor.thresholds),
            settings.monitor.poll_interval,
            stop
        )
    );
    Ok(result?)
}
