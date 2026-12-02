use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;

use crate::ports::Readiness;

const ANSWER_WITHIN: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
pub struct Started(Arc<AtomicBool>);

impl Started {
    pub fn mark(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Readiness for Started {
    async fn ready(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.0.load(Ordering::Relaxed), "still starting");
        Ok(())
    }
}

pub fn router<R: Readiness + Send + Sync + 'static>(dependency: R) -> Router {
    Router::new()
        .route("/healthz", get(|| async { StatusCode::OK }))
        .route("/readyz", get(readyz::<R>))
        .with_state(Arc::new(dependency))
}

async fn readyz<R: Readiness>(State(dependency): State<Arc<R>>) -> StatusCode {
    match tokio::time::timeout(ANSWER_WITHIN, dependency.ready()).await {
        Ok(Ok(())) => StatusCode::OK,
        Ok(Err(error)) => {
            eprintln!("Iron Vox not ready: {error:#}");
            StatusCode::SERVICE_UNAVAILABLE
        }
        Err(_) => {
            eprintln!("Iron Vox not ready: no answer in time");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

#[cfg(test)]
mod tests;
