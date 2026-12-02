use bullmq::options::RedisConnectionOptions;
use bullmq::types::{BackoffStrategy, RemoveOnFinish};
use bullmq::{FlowJob, FlowProducer, FlowProducerOptions, JobOptions};
use tokio::sync::OnceCell;

use crate::adapters::backoff;
use crate::dto::{NotificationDto, MAIL_JOB};
use crate::ports::JobQueue;

pub struct NotificationQueues {
    connection: RedisConnectionOptions,
    producer: OnceCell<FlowProducer>,
    attempts: u32,
}

impl NotificationQueues {
    pub fn new(connection: RedisConnectionOptions, attempts: u32) -> Self {
        Self {
            connection,
            producer: OnceCell::new(),
            attempts,
        }
    }

    async fn producer(&self) -> bullmq::Result<&FlowProducer> {
        self.producer
            .get_or_try_init(|| {
                let options = FlowProducerOptions::new().connection(self.connection.clone());
                FlowProducer::with_options(options)
            })
            .await
    }
}

impl JobQueue for NotificationQueues {
    async fn enqueue(&self, jobs: Vec<NotificationDto>) -> anyhow::Result<()> {
        if jobs.is_empty() {
            return Ok(());
        }
        let options = JobOptions::default()
            .attempts(self.attempts)
            .backoff(BackoffStrategy::Custom(backoff::NAME.into()))
            .remove_on_complete(RemoveOnFinish::Count(100))
            .remove_on_fail(RemoveOnFinish::Count(1000));
        let flows = jobs
            .into_iter()
            .map(|job| {
                Ok(FlowJob::new(MAIL_JOB, job.channel.queue(), job)?.options(options.clone()))
            })
            .collect::<bullmq::Result<Vec<_>>>()?;
        self.producer().await?.add_bulk(flows).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
