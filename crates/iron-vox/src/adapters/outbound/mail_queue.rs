use bullmq::options::RedisConnectionOptions;
use bullmq::types::{BackoffStrategy, RemoveOnFinish};
use bullmq::{JobOptions, Queue, QueueOptions};

use crate::domain::Notice;
use crate::ports::Notifications;

use crate::dto::{NotificationDto, MAIL_JOB, MAIL_QUEUE};

pub struct MailQueue(Queue);

impl MailQueue {
    pub async fn connect(connection: RedisConnectionOptions) -> bullmq::Result<Self> {
        let jobs = JobOptions::default()
            .attempts(5)
            .backoff(BackoffStrategy::Exponential(5_000))
            .remove_on_complete(RemoveOnFinish::Count(100))
            .remove_on_fail(RemoveOnFinish::Count(1000));
        let options = QueueOptions::new()
            .connection(connection)
            .default_job_options(jobs);
        Ok(Self(Queue::with_options(MAIL_QUEUE, options).await?))
    }
}

impl Notifications for MailQueue {
    async fn publish(&self, notice: Notice) -> anyhow::Result<()> {
        self.0.add(MAIL_JOB, NotificationDto::email(notice)).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
