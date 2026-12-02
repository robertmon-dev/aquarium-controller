use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use super::*;
use crate::adapters::inbound::worker::{run_until_shutdown, start_worker};
use crate::ports::{Delivery, DeliveryError};
use crate::{domain::Notice, dto::NotificationChannel};
use bullmq::worker::WorkerEvent;
use bullmq::{Queue, QueueOptions, Worker};
use tokio_util::sync::CancellationToken;

struct RetryOnce(Arc<OnceLock<Instant>>);

impl Delivery for RetryOnce {
    async fn deliver(&self, job: NotificationDto) -> Result<(), DeliveryError> {
        if job.kind != Notice::TelemetryMissing {
            return Err(DeliveryError::Permanent(anyhow::anyhow!(
                "unexpected payload"
            )));
        }
        if self.0.set(Instant::now()).is_ok() {
            return Err(anyhow::anyhow!("temporary delivery failure").into());
        }
        Ok(())
    }
}

async fn completed(worker: &Worker) -> anyhow::Result<String> {
    tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(event) = worker.next_event().await {
            if let WorkerEvent::Completed { job_id, .. } = event {
                return Ok(job_id);
            }
        }
        anyhow::bail!("worker stopped before delivery")
    })
    .await?
}

#[tokio::test]
#[ignore = "requires a dedicated empty Redis instance at IRON_VOX_TEST_REDIS_URL"]
async fn each_channel_retries_its_queued_job_and_stops_on_request() -> anyhow::Result<()> {
    let redis = RedisConnectionOptions::new().url(std::env::var("IRON_VOX_TEST_REDIS_URL")?);
    let producer = NotificationQueues::new(redis.clone(), 5);
    let channels = [NotificationChannel::Email, NotificationChannel::Sms];
    producer
        .enqueue(
            channels
                .map(|channel| NotificationDto {
                    subscription_id: None,
                    celsius: None,
                    raised_at_epoch_s: None,
                    subject: None,
                    kind: Notice::TelemetryMissing,
                    channel,
                })
                .to_vec(),
        )
        .await?;
    let mut running = Vec::new();
    for channel in channels {
        let name = channel.queue();
        let first_failure = Arc::new(OnceLock::new());
        let delivery = RetryOnce(Arc::clone(&first_failure));
        let worker = start_worker(redis.clone(), name, 2, delivery).await?;
        let id = completed(&worker).await?;
        let waited = first_failure.get().expect("first attempt failed").elapsed();
        assert!(
            waited >= Duration::from_millis(2_500),
            "{name} retried after {waited:?}"
        );
        let queue =
            Queue::with_options(name, QueueOptions::new().connection(redis.clone())).await?;
        let job = queue.get_job(&id).await?.expect("completed job retained");
        assert_eq!(job.attempts_made(), 2);
        running.push((name, worker));
    }
    let stop = CancellationToken::new();
    stop.cancel();
    run_until_shutdown(running, stop).await
}

#[tokio::test]
async fn nothing_to_send_needs_no_redis() -> anyhow::Result<()> {
    let unreachable = RedisConnectionOptions::new().url("redis://127.0.0.1:1".to_owned());
    NotificationQueues::new(unreachable, 5)
        .enqueue(Vec::new())
        .await
}
