mod adapters;
mod application;
mod domain;
mod dto;
mod ports;

use std::env;
use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::{Client, Url};

use adapters::{
    inbound::{polling, push_http, settings_http, worker},
    outbound::{
        influx::Influx, job_queue::NotificationQueues, postgres::PostgresPreferences, push::Push,
        sendgrid::SendGrid, twilio::Twilio,
    },
};
use application::SelectedNotifications;
use bullmq::options::RedisConnectionOptions;
use dto::NotificationChannel;
use sqlx::postgres::PgConnectOptions;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

fn required(name: &str) -> Result<String> {
    let value = env::var(name).with_context(|| format!("missing {name}"))?;
    anyhow::ensure!(!value.trim().is_empty(), "{name} is empty");
    Ok(value)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    if env::args().nth(1).as_deref() == Some("--version") {
        println!("iron-vox {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let stop = CancellationToken::new();
    let service = run(stop.clone());
    tokio::pin!(service);
    tokio::select! {
        result = &mut service => return result,
        signal = shutdown_signal() => signal?,
    }
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(17), service)
        .await
        .context("shutdown deadline expired")?
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut term = signal(SignalKind::terminate())?;
        let mut quit = signal(SignalKind::quit())?;
        let mut hangup = signal(SignalKind::hangup())?;
        let mut pipe = signal(SignalKind::pipe())?;
        tokio::select! {
            _ = interrupt.recv() => Ok(()),
            _ = quit.recv() => Ok(()),
            _ = hangup.recv() => Ok(()),
            _ = pipe.recv() => Ok(()),
            _ = term.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

async fn run(stop: CancellationToken) -> Result<()> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let redis = RedisConnectionOptions::new().url(required("REDIS_URL")?);
    let background = match env::args().nth(1).as_deref() {
        Some("mail-worker") => {
            let mailer = SendGrid {
                client: client.clone(),
                api_key: required("SENDGRID_API_KEY")?,
                from: required("MAIL_FROM")?,
                to: required("MAIL_TO")?,
            };
            Some(
                worker::start_worker(redis.clone(), NotificationChannel::Email.queue(), mailer)
                    .await?,
            )
        }
        Some("sms-worker") => {
            let sms = Twilio {
                client: client.clone(),
                account: required("TWILIO_ACCOUNT_SID")?,
                auth_token: required("TWILIO_AUTH_TOKEN")?,
                from: required("SMS_FROM")?,
                to: required("SMS_TO")?,
            };
            Some(worker::start_worker(redis.clone(), NotificationChannel::Sms.queue(), sms).await?)
        }
        Some("push-worker") => {
            let push = Push {
                client: client.clone(),
                db: PostgresPreferences::connect(PgConnectOptions::new()).await?,
                expo_access_token: env::var("EXPO_ACCESS_TOKEN").ok().filter(|s| !s.is_empty()),
                vapid_private_key: env::var("VAPID_PRIVATE_KEY").unwrap_or_default(),
                vapid_subject: env::var("VAPID_SUBJECT").unwrap_or_default(),
            };
            Some(
                worker::start_worker(redis.clone(), NotificationChannel::WebPush.queue(), push)
                    .await?,
            )
        }
        Some(other) => anyhow::bail!("unknown role {other}"),
        None => None,
    };
    if let Some(background) = background {
        return worker::run_until_shutdown(background, stop).await;
    }
    let influx = Influx {
        client,
        endpoint: Url::parse(&required("INFLUX_URL")?)?.join("/api/v2/query")?,
        org: required("INFLUX_ORG")?,
        bucket: required("INFLUX_BUCKET")?,
        token: env::var("INFLUX_READ_TOKEN").context("missing INFLUX_READ_TOKEN")?,
    };
    let preferences = PostgresPreferences::connect(PgConnectOptions::new()).await?;
    let token = env::var("API_TOKEN").unwrap_or_default();
    let api = settings_http::router(preferences.clone(), token.clone()).merge(push_http::router(
        preferences.clone(),
        token,
        env::var("VAPID_PUBLIC_KEY").unwrap_or_default(),
    ));
    let notifications = SelectedNotifications {
        preferences,
        queue: NotificationQueues::connect(redis).await?,
    };
    let listener = TcpListener::bind("0.0.0.0:8081").await?;
    let http = axum::serve(listener, api).with_graceful_shutdown(stop.clone().cancelled_owned());
    let (result, ()) = tokio::join!(
        async { http.await },
        polling::run(influx, notifications, stop)
    );
    Ok(result?)
}
