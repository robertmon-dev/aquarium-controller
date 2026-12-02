use bullmq::options::RedisConnectionOptions;
use bullmq::types::{BackoffStrategy, RemoveOnFinish};
use bullmq::{FlowJob, FlowProducer, FlowProducerOptions, JobOptions};

use crate::dto::{NotificationDto, MAIL_JOB};
use crate::ports::JobQueue;

pub struct NotificationQueues(FlowProducer);

impl NotificationQueues {
    pub async fn connect(connection: RedisConnectionOptions) -> bullmq::Result<Self> {
        let producer =
            FlowProducer::with_options(FlowProducerOptions::new().connection(connection)).await?;
        Ok(Self(producer))
    }
}

impl JobQueue for NotificationQueues {
    async fn enqueue(&self, jobs: Vec<NotificationDto>) -> anyhow::Result<()> {
        let options = JobOptions::default()
            .attempts(5)
            .backoff(BackoffStrategy::Exponential(5_000))
            .remove_on_complete(RemoveOnFinish::Count(100))
            .remove_on_fail(RemoveOnFinish::Count(1000));
        let flows = jobs
            .into_iter()
            .map(|job| {
                Ok(FlowJob::new(MAIL_JOB, job.channel.queue(), job)?.options(options.clone()))
            })
            .collect::<bullmq::Result<Vec<_>>>()?;
        self.0.add_bulk(flows).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
