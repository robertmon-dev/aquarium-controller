use anyhow::Result;
use bullmq::options::RedisConnectionOptions;
use reqwest::Client;
use sqlx::postgres::PgConnectOptions;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::adapters::inbound::health_http::{self, Started};
use crate::adapters::inbound::worker::{self, Running};
use crate::adapters::outbound::{
    postgres::PostgresPreferences, push::Push, sendgrid::SendGrid, twilio::Twilio,
};
use crate::dto::NotificationChannel;
use crate::ports::Delivery;
use crate::settings::{MailSettings, PushSettings, SmsSettings, WorkerSettings};

pub async fn run(settings: WorkerSettings, client: Client, stop: CancellationToken) -> Result<()> {
    let listener = TcpListener::bind(settings.health_listen).await?;
    serve(listener, settings, client, stop).await
}

async fn serve(
    listener: TcpListener,
    settings: WorkerSettings,
    client: Client,
    stop: CancellationToken,
) -> Result<()> {
    let ready = Started::default();
    let closing = CancellationToken::new();
    let health = axum::serve(listener, health_http::router(ready.clone()))
        .with_graceful_shutdown(closing.clone().cancelled_owned());
    let work = async {
        let result = deliver(settings, client, stop, ready).await;
        closing.cancel();
        result
    };
    let (served, worked) = tokio::join!(async { health.await }, work);
    worked?;
    Ok(served?)
}

async fn deliver(
    settings: WorkerSettings,
    client: Client,
    stop: CancellationToken,
    ready: Started,
) -> Result<()> {
    let mut running = Vec::new();
    let started = stop
        .run_until_cancelled(start_all(settings, client, &mut running))
        .await;

    if let Some(Err(error)) = started {
        let halted = CancellationToken::new();
        halted.cancel();
        if let Err(close) = worker::run_until_shutdown(running, halted).await {
            eprintln!("Iron Vox: {close:#}");
        }
        return Err(error);
    }
    if started.is_some() {
        ready.mark();
        if running.is_empty() {
            eprintln!("Iron Vox: WORKERS is empty, nothing to deliver");
        }
    }
    worker::run_until_shutdown(running, stop).await
}

async fn start_all(
    settings: WorkerSettings,
    client: Client,
    running: &mut Vec<Running>,
) -> Result<()> {
    let redis = RedisConnectionOptions::new().url(settings.redis_url.expose().to_owned());
    let mail = settings.mail.map(|mail| mailer(mail, client.clone()));
    let sms = settings.sms.map(|sms| texter(sms, client.clone()));
    let push = match settings.push {
        Some(push) => Some(pusher(push, client).await?),
        None => None,
    };

    if let Some((delivery, concurrency)) = mail {
        start(
            running,
            &redis,
            NotificationChannel::Email,
            concurrency,
            delivery,
        )
        .await?;
    }
    if let Some((delivery, concurrency)) = sms {
        start(
            running,
            &redis,
            NotificationChannel::Sms,
            concurrency,
            delivery,
        )
        .await?;
    }
    if let Some((delivery, concurrency)) = push {
        start(
            running,
            &redis,
            NotificationChannel::WebPush,
            concurrency,
            delivery,
        )
        .await?;
    }
    Ok(())
}

async fn start(
    running: &mut Vec<Running>,
    redis: &RedisConnectionOptions,
    channel: NotificationChannel,
    concurrency: usize,
    delivery: impl Delivery + Send + Sync + 'static,
) -> bullmq::Result<()> {
    let queue = channel.queue();
    let started = worker::start_worker(redis.clone(), queue, concurrency, delivery).await?;
    running.push((queue, started));
    Ok(())
}

fn mailer(settings: MailSettings, client: Client) -> (SendGrid, usize) {
    let mailer = SendGrid {
        client,
        api_key: settings.api_key.expose().to_owned(),
        from: settings.from,
        to: settings.to,
    };
    (mailer, settings.concurrency)
}

fn texter(settings: SmsSettings, client: Client) -> (Twilio, usize) {
    let texter = Twilio {
        client,
        account: settings.account,
        auth_token: settings.auth_token.expose().to_owned(),
        from: settings.from,
        to: settings.to,
    };
    (texter, settings.concurrency)
}

async fn pusher(settings: PushSettings, client: Client) -> Result<(Push, usize)> {
    let (vapid_private_key, vapid_subject) = settings
        .vapid
        .map(|vapid| (vapid.private_key.expose().to_owned(), vapid.subject))
        .unwrap_or_default();
    let push = Push {
        client,
        db: PostgresPreferences::connect(PgConnectOptions::new()).await?,
        expo_access_token: settings
            .expo_access_token
            .map(|token| token.expose().to_owned()),
        vapid_private_key,
        vapid_subject,
    };
    Ok((push, settings.concurrency))
}

#[cfg(test)]
mod tests;
