use bullmq::options::RedisConnectionOptions;
use bullmq::types::{BackoffStrategy, RemoveOnFinish};
use bullmq::{FlowJob, FlowProducer, FlowProducerOptions, JobOptions};

use crate::adapters::backoff;
use crate::dto::{NotificationDto, MAIL_JOB};
use crate::ports::JobQueue;

pub struct NotificationQueues {
    producer: FlowProducer,
    attempts: u32,
}

impl NotificationQueues {
    pub async fn connect(
        connection: RedisConnectionOptions,
        attempts: u32,
    ) -> bullmq::Result<Self> {
        let producer =
            FlowProducer::with_options(FlowProducerOptions::new().connection(connection)).await?;
        Ok(Self { producer, attempts })
    }
}

impl JobQueue for NotificationQueues {
    async fn enqueue(&self, jobs: Vec<NotificationDto>) -> anyhow::Result<()> {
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
        self.producer.add_bulk(flows).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
