use std::sync::Arc;

use bullmq::options::RedisConnectionOptions;
use bullmq::worker::WorkerEvent;
use bullmq::{Job, Worker, WorkerOptions};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::adapters::backoff;
use crate::dto::{QueuedNotification, MAIL_JOB};
use crate::ports::{Delivery, DeliveryError};

pub async fn start_worker(
    connection: RedisConnectionOptions,
    queue: &'static str,
    concurrency: usize,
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
                delivery.deliver(job).await.map_err(queue_error)?;
                Ok(serde_json::Value::Null)
            }
        },
        WorkerOptions::new()
            .connection(connection)
            .concurrency(concurrency)
            .backoff_strategy(backoff::strategy()),
    )
    .await
}

fn queue_error(error: DeliveryError) -> bullmq::Error {
    match error {
        DeliveryError::Permanent(error) => bullmq::Error::Unrecoverable(format!("{error:#}")),
        DeliveryError::Transient(error) => bullmq::Error::ProcessingError(format!("{error:#}")),
    }
}

const CLOSE_TIMEOUT_MS: u64 = 15_000;

pub type Running = (&'static str, Worker);

pub async fn run_until_shutdown(
    workers: Vec<Running>,
    stop: CancellationToken,
) -> anyhow::Result<()> {
    if workers.is_empty() {
        stop.cancelled().await;
        return Ok(());
    }
    let halt = stop.child_token();
    let mut watchers = JoinSet::new();
    for (queue, worker) in workers {
        watchers.spawn(watch(queue, worker, halt.clone()));
    }
    let mut result = Ok(());
    while let Some(joined) = watchers.join_next().await {
        halt.cancel();
        result = result.and(joined.map_err(anyhow::Error::from).and_then(|r| r));
    }
    result
}

async fn watch(queue: &'static str, worker: Worker, halt: CancellationToken) -> anyhow::Result<()> {
    let unexpected = loop {
        tokio::select! {
            biased;
            _ = halt.cancelled() => break false,
            event = worker.next_event() => match event {
                Some(WorkerEvent::Failed { job_id, error }) => {
                    eprintln!("Iron Vox {queue} job {job_id}: {error}");
                }
                Some(WorkerEvent::Error(error)) => eprintln!("Iron Vox {queue}: {error}"),
                Some(WorkerEvent::Closed) | None => break true,
                _ => {}
            }
        }
    };
    worker.close(CLOSE_TIMEOUT_MS).await?;
    anyhow::ensure!(!unexpected, "worker {queue} stopped unexpectedly");
    Ok(())
}

#[cfg(test)]
mod tests;
