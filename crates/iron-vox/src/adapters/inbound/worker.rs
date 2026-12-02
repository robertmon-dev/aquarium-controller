use std::sync::Arc;

use bullmq::options::RedisConnectionOptions;
use bullmq::worker::WorkerEvent;
use bullmq::{Job, Worker, WorkerOptions};

use crate::dto::{QueuedNotification, MAIL_JOB};
use crate::ports::Delivery;

pub async fn start_worker(
    connection: RedisConnectionOptions,
    queue: &'static str,
    delivery: impl Delivery + Send + Sync + 'static,
) -> bullmq::Result<Worker> {
    let delivery = Arc::new(delivery);
    Worker::with_options(
        queue,
        move |job: Job, _| {
            let delivery = Arc::clone(&delivery);
            async move {
                if job.name() != MAIL_JOB {
                    return Err(bullmq::Error::Unrecoverable(
                        "unknown notification job".into(),
                    ));
                }
                let payload: QueuedNotification = serde_json::from_value(job.data().clone())
                    .map_err(|e| {
                        bullmq::Error::Unrecoverable(format!("invalid notification job: {e}"))
                    })?;
                let job = payload.into_dto();
                if job.channel.queue() != queue {
                    return Err(bullmq::Error::Unrecoverable(
                        "channel does not match queue".into(),
                    ));
                }
                delivery
                    .deliver(job)
                    .await
                    .map_err(|e| bullmq::Error::ProcessingError(e.to_string()))?;
                Ok(serde_json::Value::Null)
            }
        },
        WorkerOptions::new().connection(connection),
    )
    .await
}

pub async fn run_until_shutdown(
    worker: Worker,
    stop: tokio_util::sync::CancellationToken,
) -> anyhow::Result<()> {
    loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => break,
            event = worker.next_event() => match event {
                Some(WorkerEvent::Failed { job_id, error }) => eprintln!("Notification job {job_id}: {error}"),
                Some(WorkerEvent::Error(error)) => eprintln!("Notification worker: {error}"),
                Some(WorkerEvent::Closed) | None => break,
                _ => {}
            }
        }
    }
    worker.close(15_000).await?;
    Ok(())
}
