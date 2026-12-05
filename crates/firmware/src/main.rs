mod board;
mod diagnostics;
mod startup;

use anyhow::Context;
use aquarium_controller::settings::{RunMode, Settings};
use esp_idf_hal::peripherals::Peripherals;
use esp_idf_svc::io::vfs::MountedEventfs;
use esp_idf_svc::sys::link_patches;
use std::time::Duration;
use tokio::task::LocalSet;
use tracing::{error, info};

const SETTINGS: Settings = Settings::from_env();

const STARTUP_RETRY: Duration = Duration::from_secs(10);

fn main() -> anyhow::Result<()> {
    link_patches();

    let result = boot();
    if matches!(SETTINGS.run_mode, RunMode::Normal | RunMode::Debug) {
        restart(result.as_ref().err());
    }
    result
}

fn boot() -> anyhow::Result<()> {
    let board = board::Board::with_co2_valve_closed(
        Peripherals::take().context("Peripherals already taken")?,
    )?;

    init_logging();

    info!("Booted system controller");

    let _eventfs = MountedEventfs::mount(5).context("Failed to mount eventfd VFS for tokio")?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("Failed to build tokio runtime")?;

    let local = LocalSet::new();
    runtime.block_on(local.run_until(Box::pin(run(board))))
}

fn restart(error: Option<&anyhow::Error>) -> ! {
    init_logging();
    match error {
        Some(error) => error!(
            error = format!("{error:#}"),
            retry_in_s = STARTUP_RETRY.as_secs(),
            "Controller failed, restarting"
        ),
        None => error!(
            retry_in_s = STARTUP_RETRY.as_secs(),
            "Controller tasks ended, restarting"
        ),
    }
    std::thread::sleep(STARTUP_RETRY);
    unsafe { esp_idf_svc::sys::esp_restart() }
}

fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_target(false)
        .with_timer(tracing_subscriber::fmt::time::uptime())
        .compact()
        .try_init();
}

async fn run(board: board::Board) -> anyhow::Result<()> {
    match SETTINGS.run_mode {
        RunMode::Normal => startup::run(board).await,
        RunMode::Debug => startup::run_debug(board).await,
        RunMode::RomDiscovery => diagnostics::discover_roms(&mut board.temperature.open()?).await,
        RunMode::AdcProbe => diagnostics::adc_probe(board.i2c).await,
        RunMode::SsrProbe => diagnostics::ssr_probe(&mut board.heaters.open()?).await,
        RunMode::RelayProbe => {
            diagnostics::probe_relays(&mut board.pumps.open()?, &mut board.reservoir.open()?).await
        }
    }
}
