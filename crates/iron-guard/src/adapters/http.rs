use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use tokio::sync::watch;

use crate::application::Status;

pub fn router(status: watch::Receiver<Status>) -> Router {
    let alive = || async { StatusCode::OK };
    Router::new()
        .route("/healthz", get(alive))
        .route("/readyz", get(alive))
        .route("/iron-guard/status", get(read))
        .with_state(status)
}

async fn read(State(status): State<watch::Receiver<Status>>) -> Json<Status> {
    Json(status.borrow().clone())
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    use super::*;

    async fn answer(status: Status, path: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (_publish, watched) = watch::channel(status);
        let server = tokio::spawn(async { axum::serve(listener, router(watched)).await });
        let mut stream = TcpStream::connect(address).await.unwrap();
        let request = format!("GET {path} HTTP/1.0\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        server.abort();
        response.lines().next().unwrap_or_default().to_owned()
    }

    #[tokio::test]
    async fn a_failing_backup_does_not_make_the_guard_unhealthy() {
        let failing = Status {
            configured: true,
            last_failure: Some("repository"),
            ..Status::default()
        };
        for path in ["/healthz", "/readyz"] {
            let line = answer(failing.clone(), path).await;
            assert!(line.ends_with("200 OK"), "{path}: {line}");
        }
    }
}
