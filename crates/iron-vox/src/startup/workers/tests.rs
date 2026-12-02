use std::collections::HashMap;
use std::time::Duration;

use reqwest::StatusCode;
use tokio::time::{sleep, timeout};

use super::*;

fn settings(redis: &str, workers: &str) -> Result<WorkerSettings> {
    let vars = HashMap::from([
        ("REDIS_URL", redis),
        ("WORKERS", workers),
        ("SENDGRID_API_KEY", "key"),
        ("MAIL_FROM", "from@example.com"),
        ("MAIL_TO", "to@example.com"),
    ]);
    WorkerSettings::from_vars(|name| vars.get(name).map(|value| (*value).to_owned()))
}

async fn probes(settings: WorkerSettings) -> Result<(StatusCode, StatusCode)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let stop = CancellationToken::new();
    let asking = async {
        sleep(Duration::from_millis(300)).await;
        let client = Client::new();
        let alive = client.get(format!("{base}/healthz")).send().await;
        let ready = client.get(format!("{base}/readyz")).send().await;
        stop.cancel();
        anyhow::Ok((alive?.status(), ready?.status()))
    };
    let serving = serve(listener, settings, Client::new(), stop.clone());
    let (served, answers) = timeout(Duration::from_secs(20), async {
        tokio::join!(serving, asking)
    })
    .await?;
    served?;
    answers
}

#[tokio::test]
async fn a_worker_still_waiting_for_redis_is_alive_but_not_ready() -> Result<()> {
    let silent = TcpListener::bind("127.0.0.1:0").await?;
    let redis = format!("redis://{}", silent.local_addr()?);
    let answers = probes(settings(&redis, "mail")?).await?;
    assert_eq!(answers, (StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE));
    Ok(())
}

#[tokio::test]
async fn a_worker_with_nothing_to_deliver_is_ready() -> Result<()> {
    let answers = probes(settings("redis://127.0.0.1:1", "")?).await?;
    assert_eq!(answers, (StatusCode::OK, StatusCode::OK));
    Ok(())
}
