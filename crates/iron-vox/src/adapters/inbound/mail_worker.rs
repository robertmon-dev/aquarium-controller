use std::sync::Arc;

use bullmq::options::RedisConnectionOptions;
use bullmq::worker::WorkerEvent;
use bullmq::{Job, Worker, WorkerOptions};

use crate::dto::{QueuedNotification, MAIL_JOB, MAIL_QUEUE};
use crate::ports::Notifications;

pub async fn start_worker(
    connection: RedisConnectionOptions,
    mailer: impl Notifications + Send + Sync + 'static,
) -> bullmq::Result<Worker> {
    let mailer = Arc::new(mailer);
    Worker::with_options(
        MAIL_QUEUE,
        move |job: Job, _| {
            let mailer = Arc::clone(&mailer);
            async move {
                if job.name() != MAIL_JOB {
                    return Err(bullmq::Error::Unrecoverable("unknown mail job".into()));
                }
                let payload: QueuedNotification = serde_json::from_value(job.data().clone())
                    .map_err(|e| bullmq::Error::Unrecoverable(format!("invalid mail job: {e}")))?;
                mailer
                    .publish(payload.kind())
                    .await
                    .map_err(|e| bullmq::Error::ProcessingError(e.to_string()))?;
                Ok(serde_json::Value::Null)
            }
        },
        WorkerOptions::new().connection(connection),
    )
    .await
}

pub async fn run_until_shutdown(worker: Worker) -> anyhow::Result<()> {
    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            result = &mut shutdown => {
                result?;
                break;
            }
            event = worker.next_event() => match event {
                Some(WorkerEvent::Failed { job_id, error }) => eprintln!("Mail job {job_id}: {error}"),
                Some(WorkerEvent::Error(error)) => eprintln!("Mail worker: {error}"),
                Some(WorkerEvent::Closed) | None => break,
                _ => {}
            }
        }
    }
    worker.close(15_000).await?;
    Ok(())
}
