use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;
use crate::adapters::inbound::worker::{run_until_shutdown, start_worker};
use crate::{domain::Notice, dto::NotificationChannel, ports::Delivery};
use bullmq::worker::WorkerEvent;
use bullmq::{Queue, QueueOptions, Worker};
use tokio_util::sync::CancellationToken;

struct RetryOnce(AtomicBool);

impl Delivery for RetryOnce {
    async fn deliver(&self, job: NotificationDto) -> anyhow::Result<()> {
        anyhow::ensure!(job.kind == Notice::TelemetryMissing, "unexpected payload");
        anyhow::ensure!(
            self.0.swap(true, Ordering::Relaxed),
            "temporary delivery failure"
        );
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
    let producer = NotificationQueues::connect(redis.clone()).await?;
    let channels = [NotificationChannel::Email, NotificationChannel::Sms];
    producer
        .enqueue(
            channels
                .map(|channel| NotificationDto {
                    subscription_id: None,
                    kind: Notice::TelemetryMissing,
                    channel,
                })
                .to_vec(),
        )
        .await?;
    let mut running = Vec::new();
    for channel in channels {
        let name = channel.queue();
        let worker =
            start_worker(redis.clone(), name, 2, RetryOnce(AtomicBool::new(false))).await?;
        let id = completed(&worker).await?;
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
