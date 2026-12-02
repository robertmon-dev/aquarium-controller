use reqwest::{Client, StatusCode};
use tokio::net::TcpListener;

use super::*;

#[derive(Clone, Copy)]
enum Database {
    Up,
    Down,
    Silent,
}

impl Readiness for Database {
    async fn ready(&self) -> anyhow::Result<()> {
        match self {
            Self::Up => Ok(()),
            Self::Down => anyhow::bail!("connection refused"),
            Self::Silent => std::future::pending().await,
        }
    }
}

async fn probe(dependency: Database, path: &str) -> anyhow::Result<StatusCode> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}{path}", listener.local_addr()?);
    let server = tokio::spawn(async move { axum::serve(listener, router(dependency)).await });
    let status = Client::new().get(url).send().await?.status();
    server.abort();
    Ok(status)
}

#[tokio::test]
async fn a_lost_dependency_makes_the_service_unready_but_not_dead() -> anyhow::Result<()> {
    assert_eq!(probe(Database::Up, "/readyz").await?, StatusCode::OK);
    assert_eq!(
        probe(Database::Down, "/readyz").await?,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(probe(Database::Down, "/healthz").await?, StatusCode::OK);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_dependency_that_never_answers_counts_as_unready() {
    let answer = readyz(State(Arc::new(Database::Silent))).await;
    assert_eq!(answer, axum::http::StatusCode::SERVICE_UNAVAILABLE);
}
