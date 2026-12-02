use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;
use crate::adapters::inbound::mail_worker::start_worker;
use bullmq::worker::WorkerEvent;

struct RetryOnce(AtomicBool);

impl Notifications for RetryOnce {
    async fn publish(&self, notice: Notice) -> anyhow::Result<()> {
        anyhow::ensure!(
            notice == Notice::TelemetryMissing,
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
    let queue = MailQueue::connect(redis.clone()).await?;
    queue.publish(Notice::TelemetryMissing).await?;
    let worker = start_worker(redis, RetryOnce(AtomicBool::new(false))).await?;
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
    let completed = queue.0.get_job(&id).await?.expect("completed job retained");
    assert_eq!(completed.attempts_made(), 2);
    Ok(())
}
