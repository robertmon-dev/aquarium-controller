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
    inbound::{mail_worker, polling},
    outbound::{influx::Influx, mail_queue::MailQueue, sendgrid::SendGrid},
};
use bullmq::options::RedisConnectionOptions;

fn required(name: &str) -> Result<String> {
    let value = env::var(name).with_context(|| format!("missing {name}"))?;
    anyhow::ensure!(!value.trim().is_empty(), "{name} is empty");
    Ok(value)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let redis = RedisConnectionOptions::new().url(required("REDIS_URL")?);
    match env::args().nth(1).as_deref() {
        Some("mail-worker") => {
            let mailer = SendGrid {
                client,
                api_key: required("SENDGRID_API_KEY")?,
                from: required("MAIL_FROM")?,
                to: required("MAIL_TO")?,
            };
            let worker = mail_worker::start_worker(redis, mailer).await?;
            return mail_worker::run_until_shutdown(worker).await;
        }
        Some(other) => anyhow::bail!("unknown role {other}"),
        None => {}
    }
    let influx = Influx {
        client,
        endpoint: Url::parse(&required("INFLUX_URL")?)?.join("/api/v2/query")?,
        org: required("INFLUX_ORG")?,
        bucket: required("INFLUX_BUCKET")?,
        token: env::var("INFLUX_READ_TOKEN").context("missing INFLUX_READ_TOKEN")?,
    };
    let notifications = MailQueue::connect(redis).await?;
    polling::run(influx, notifications).await
}
