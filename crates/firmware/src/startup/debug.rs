use std::sync::Arc;

use anyhow::Context;
use aquarium_controller::adapters::outbound::nvs_worker::NvsWorker;
use aquarium_core::adapters::inbound::http;
use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;
use aquarium_core::application::co2::Co2Service;
use aquarium_core::application::{
    debug_loop, stored_ph_floor, DebugOutputs, DebugPorts, DebugSources, DebugTiming,
    TelemetryCollector, TelemetryConfig, TelemetrySources,
};
use aquarium_core::domain::debug::DebugLimits;
use aquarium_core::domain::metrics::RunMode;
use aquarium_core::domain::supervision::LoopName;
use aquarium_core::ports::inbound::{DebugControl, HeaterControl};
use std::net::TcpListener;
use tokio::sync::Notify;
use tracing::warn;

use super::control::{Heaters, Pumps};
use super::monitoring::{self, health_watch};
use super::sensors::SensorBuses;
use super::supervision::{log_last_reset, Heartbeats};
use super::{network, optional, sensors};
use crate::board::Board;
use crate::SETTINGS;
use aquarium_controller::adapters::outbound::flood::FloodInputs;
use aquarium_controller::adapters::outbound::nvs_co2::NvsCo2Store;
use aquarium_controller::infrastructure::clock::SystemClock;
use aquarium_controller::infrastructure::reset;
use aquarium_controller::infrastructure::system_health::EspSystemHealth;

pub(crate) async fn run(board: Board) -> anyhow::Result<()> {
    let last_reset = reset::last_reset();
    log_last_reset(&last_reset);
    let heartbeats = Heartbeats::new();
    let _reserved_outputs = board.reserved.hold_low()?;
    let components = &SETTINGS.components;
    warn!("Debug mode: control loops are off, every output is driven from /api/debug");

    let hardware = DebugPorts::new(
        board.pumps.open()?,
        board.reservoir.open()?,
        board.heaters.open()?,
        board.rgbw.open(SETTINGS.lighting.pwm_freq_hz)?,
        board.sump_light.open()?,
        board.co2,
    );
    let service = Arc::new(DebugOutputs::new(
        hardware,
        DebugLimits {
            output: SETTINGS.debug.output_limit,
            heater: SETTINGS.debug.heater_limit,
        },
    ));
    if let Err(error) = service.all_off() {
        warn!(?error, "Could not switch every output off at boot");
    }
    let flood = components
        .flood
        .is_running()
        .then(|| FloodInputs::new(board.flood.0, board.flood.1))
        .transpose()
        .context("Failed to initialize flood alarm inputs")?;

    let (partition, nvs_alarm) = monitoring::nvs();
    let nvs_partition = partition.clone().map(NvsWorker::spawn).transpose()?;
    let cutoff_celsius = Heaters::load(nvs_partition.clone())?
        .service
        .settings()
        .cutoff_celsius;
    let ph_floor = stored_ph_floor(
        &NvsCo2Store::new(nvs_partition.clone()),
        SETTINGS.co2.defaults,
    );

    let temperature = sensors::temperature(board.temperature)?;
    let wifi_loop = network::wifi(board.modem, partition)?;
    let clock = Arc::new(
        SystemClock::new(SETTINGS.timezone, components.wifi.is_initialized())
            .context("Failed to start SNTP")?,
    );
    let store = Arc::new(InMemoryTelemetryStore::new());

    let SensorBuses {
        i2c,
        _level_bus,
        levels,
        level_loop,
        floats,
        float_loop,
        float_feed,
    } = sensors::buses(board.i2c, board.level_i2c, &heartbeats)?;
    let drained = Pumps::load(
        Pumps::open_store(nvs_partition.clone()),
        false,
        Arc::clone(&clock),
        None,
        None,
    )
    .service
    .drained_feed();
    let calibration = sensors::calibration(nvs_partition, drained.clone())?;
    let analog = i2c.and_then(sensors::analog);

    let collector = TelemetryCollector::new(
        TelemetrySources {
            temperature,
            clock,
            health: EspSystemHealth::new(last_reset, heartbeats.slot()),
            lighting: Arc::clone(&service),
            levels: Arc::clone(&levels),
            analog,
            calibration: Arc::clone(&calibration),
            heaters: Arc::clone(&service),
            pumps: Arc::clone(&service),
            reservoir: Arc::clone(&service),
            sump_light: Arc::clone(&service),
            co2: None::<Arc<Co2Service<NvsCo2Store>>>,
        },
        Arc::clone(&store),
        TelemetryConfig {
            target_celsius: SETTINGS.sensors.target_celsius,
            ph_nominal_volts_per_ph: SETTINGS.sensors.ph.nominal_volts_per_ph,
            level_stale: SETTINGS.pumps.timing.level_stale,
            run_mode: RunMode::Debug,
        },
    )
    .with_drained(drained.clone())
    .with_storage_sources(vec![calibration.clone()]);
    let collector = if components.floats.is_initialized() {
        collector.with_floats(floats.clone())
    } else {
        collector
    };
    let idle = Arc::new(Notify::new());
    let telemetry_loop = sensors::sensor_task(
        collector,
        heartbeats.heartbeat(LoopName::Telemetry),
        Arc::clone(&idle),
        Arc::clone(&idle),
        Arc::clone(&idle),
        Arc::clone(&idle),
        Arc::clone(&idle),
        Arc::clone(&idle),
    );

    let control_loop = debug_loop(
        Arc::clone(&service),
        DebugSources {
            flood,
            levels,
            floats: float_feed,
            drained,
            temperature: store.subscribe_temperature(),
            cutoff_celsius,
            ph: store.subscribe_ph(),
            ph_floor,
        },
        DebugTiming {
            interval: SETTINGS.debug.interlock_interval,
            level_stale: SETTINGS.pumps.timing.level_stale,
            temperature_stale: SETTINGS.heaters.watchdog,
            ph_stale: SETTINGS.co2.ph_stale,
        },
        heartbeats.heartbeat(LoopName::Debug),
    );

    let listener = TcpListener::bind(("0.0.0.0", SETTINGS.http.port))
        .context("Failed to bind HTTP listener")?;
    network::spawn_http(listener, move |listener| {
        http::run_debug(
            listener,
            store,
            calibration,
            service,
            network::http_config(),
        )
    })?;
    let health_loop = components.health.is_running().then(|| health_watch("main"));

    let expected: Vec<LoopName> = [
        (LoopName::Debug, true),
        (LoopName::Telemetry, true),
        (LoopName::Levels, level_loop.is_some()),
        (LoopName::Floats, float_loop.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, running)| running.then_some(name))
    .collect();
    heartbeats.spawn(board.twdt, Vec::new(), expected);
    tokio::join!(
        optional(Some(control_loop)),
        optional(Some(telemetry_loop)),
        optional(level_loop),
        optional(float_loop),
        optional(wifi_loop),
        optional(health_loop),
        optional(nvs_alarm),
    );

    Ok(())
}
