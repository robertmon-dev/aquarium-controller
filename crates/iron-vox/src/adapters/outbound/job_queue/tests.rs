use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;
use crate::adapters::inbound::worker::start_worker;
use crate::{domain::Notice, dto::NotificationChannel, ports::Delivery};
use bullmq::worker::WorkerEvent;
use bullmq::{Queue, QueueOptions};

struct RetryOnce(AtomicBool);

impl Delivery for RetryOnce {
    async fn deliver(&self, job: NotificationDto) -> anyhow::Result<()> {
        anyhow::ensure!(
            job.kind == Notice::TelemetryMissing,
            "unexpected mail payload"
        );
        anyhow::ensure!(
            self.0.swap(true, Ordering::Relaxed),
            "temporary delivery failure"
        );
        Ok(())
    }
}

#[tokio::test]
#[ignore = "requires a dedicated empty Redis instance at IRON_VOX_TEST_REDIS_URL"]
async fn worker_retries_a_job_queued_before_it_started() -> anyhow::Result<()> {
    let redis = RedisConnectionOptions::new().url(std::env::var("IRON_VOX_TEST_REDIS_URL")?);
    let producer = NotificationQueues::connect(redis.clone()).await?;
    let queue_name = NotificationChannel::Email.queue();
    let queue =
        Queue::with_options(queue_name, QueueOptions::new().connection(redis.clone())).await?;
    producer
        .enqueue(vec![NotificationDto::email(Notice::TelemetryMissing)])
        .await?;
    let worker = start_worker(redis, queue_name, RetryOnce(AtomicBool::new(false))).await?;
    let id = tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(event) = worker.next_event().await {
            if let WorkerEvent::Completed { job_id, .. } = event {
                return Ok(job_id);
            }
        }
        anyhow::bail!("worker stopped before delivery")
    })
    .await??;
    worker.close(5_000).await?;
    let completed = queue.get_job(&id).await?.expect("completed job retained");
    assert_eq!(completed.attempts_made(), 2);
    Ok(())
}
