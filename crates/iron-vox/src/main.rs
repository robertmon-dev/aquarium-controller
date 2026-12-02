mod adapters;
mod application;
mod domain;
mod dto;
mod ports;
mod secret;
mod settings;
mod startup;

use std::env;
use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::Client;
use settings::{ObserverSettings, WorkerSettings};
use tokio_util::sync::CancellationToken;

enum Role {
    Observer,
    Workers,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let role = match env::args().nth(1).as_deref() {
        None => Role::Observer,
        Some("worker") => Role::Workers,
        Some("--version") => {
            println!("iron-vox {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some(other) => anyhow::bail!("unknown role {other}"),
    };
    exit_on_panic();
    let stop = CancellationToken::new();
    let service = run(role, stop.clone());
    tokio::pin!(service);
    tokio::select! {
        result = &mut service => return result,
        signal = shutdown_signal() => signal?,
    }
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(17), service)
        .await
        .context("shutdown deadline expired")?
}

fn exit_on_panic() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(101);
    }));
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut term = signal(SignalKind::terminate())?;
        let mut quit = signal(SignalKind::quit())?;
        let mut hangup = signal(SignalKind::hangup())?;
        let mut pipe = signal(SignalKind::pipe())?;
        tokio::select! {
            _ = interrupt.recv() => Ok(()),
            _ = quit.recv() => Ok(()),
            _ = hangup.recv() => Ok(()),
            _ = pipe.recv() => Ok(()),
            _ = term.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

async fn run(role: Role, stop: CancellationToken) -> Result<()> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    match role {
        Role::Observer => startup::observer::run(ObserverSettings::from_env()?, client, stop).await,
        Role::Workers => startup::workers::run(WorkerSettings::from_env()?, client, stop).await,
    }
}
