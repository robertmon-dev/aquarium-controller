mod adapters;
mod application;
mod domain;
mod ports;
mod secret;
mod settings;

use std::env;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, ensure, Context, Result};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use adapters::{http, toolbox::Toolbox};
use application::{Keeper, Status};
use domain::Schedule;
use ports::Repository;
use settings::{Config, Settings};

const LISTEN: &str = "0.0.0.0:8082";
const RETRY: Duration = Duration::from_secs(3600);

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        ["--version"] => {
            println!("iron-guard {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [] => serve(Settings::from_env()?).await,
        ["init"] => {
            let (tools, ..) = Toolbox::new(configured()?);
            tools.init().await?;
            println!("Repository created");
            Ok(())
        }
        ["backup"] => {
            let (tools, plan, _) = Toolbox::new(configured()?);
            application::back_up(&tools, plan)
                .await
                .map_err(|failure| {
                    failure
                        .error
                        .context(format!("backup failed at {}", failure.stage.as_str()))
                })?;
            println!("Backup stored");
            Ok(())
        }
        ["list"] => {
            let (tools, ..) = Toolbox::new(configured()?);
            for snapshot in tools.snapshots().await? {
                let taken = snapshot.taken.duration_since(UNIX_EPOCH)?.as_secs();
                println!("{} {}", snapshot.id, time_text(taken)?);
            }
            Ok(())
        }
        ["restore", snapshot, rest @ ..] => {
            ensure!(
                rest == ["--confirm"],
                "restore overwrites both databases; add --confirm"
            );
            let (tools, ..) = Toolbox::new(configured()?);
            application::restore(&tools, snapshot).await?;
            println!("Restored {snapshot}");
            Ok(())
        }
        other => bail!("unknown command {}", other.join(" ")),
    }
}

fn configured() -> Result<Config> {
    match Settings::from_env()? {
        Settings::Configured(config) => Ok(*config),
        Settings::Unconfigured => bail!("set RESTIC_PASSWORD to enable backups"),
    }
}

fn time_text(epoch_s: u64) -> Result<String> {
    let at = time::OffsetDateTime::from_unix_timestamp(i64::try_from(epoch_s)?)?;
    Ok(format!(
        "{} {:02}:{:02} UTC",
        at.date(),
        at.hour(),
        at.minute()
    ))
}

async fn serve(settings: Settings) -> Result<()> {
    let stop = CancellationToken::new();
    let (publish, status) = watch::channel(Status::default());
    let listener = TcpListener::bind(LISTEN).await.context("binding the API")?;
    let api = axum::serve(listener, http::router(status))
        .with_graceful_shutdown(stop.clone().cancelled_owned());
    let keep = async {
        match settings {
            Settings::Unconfigured => {
                println!("Iron Guard: backups are not configured, set RESTIC_PASSWORD");
                stop.cancelled().await;
            }
            Settings::Configured(config) => {
                let (tools, plan, every) = Toolbox::new(*config);
                let schedule = Schedule {
                    every,
                    retry: RETRY,
                };
                let mut keeper = Keeper::new(schedule, plan);
                publish.send_replace(keeper.status());
                loop {
                    let wait = tokio::select! {
                        biased;
                        _ = stop.cancelled() => break,
                        wait = keeper.tick(&tools, SystemTime::now()) => wait,
                    };
                    publish.send_replace(keeper.status());
                    tokio::select! {
                        _ = stop.cancelled() => break,
                        () = tokio::time::sleep(wait) => {}
                    }
                }
            }
        }
    };
    let signalled = async {
        let result = shutdown_signal().await;
        stop.cancel();
        result
    };
    let (served, signal, ()) = tokio::join!(async { api.await }, signalled, keep);
    signal?;
    Ok(served?)
}

async fn shutdown_signal() -> std::io::Result<()> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
    }
    Ok(())
}
