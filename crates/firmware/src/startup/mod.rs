mod co2;
mod control;
mod debug;
mod lighting;
mod monitoring;
mod network;
mod sensors;
mod supervision;

use anyhow::Context;
use aquarium_controller::adapters::outbound::nvs_worker::NvsWorker;
use aquarium_core::adapters::inbound::http;
use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;
use aquarium_core::application::pump::{
    startup_pump_outputs, stored_drained, stored_flood_latch,
};
use aquarium_core::application::{TelemetryCollector, TelemetryConfig, TelemetrySources};
use aquarium_core::domain::supervision::LoopName;
use aquarium_core::ports::outbound::Supervised;
use std::future::Future;
use std::net::TcpListener;
use std::pin::Pin;
use std::sync::Arc;
use tracing::info;

use self::co2::Co2;
use self::control::{Heaters, Pumps, Reservoir};
use self::lighting::{Lighting, SumpLight};
use self::monitoring::health_watch;
use self::sensors::SensorBuses;
use self::supervision::{log_last_reset, Heartbeats};
use crate::board::Board;
use crate::SETTINGS;
use aquarium_controller::adapters::outbound::flood::FloodInputs;
use aquarium_controller::infrastructure::clock::SystemClock;
use aquarium_controller::infrastructure::reset;
use aquarium_controller::infrastructure::system_health::EspSystemHealth;

pub(super) use self::debug::run as run_debug;

pub(super) async fn run(board: Board) -> anyhow::Result<()> {
    let last_reset = reset::last_reset();
    log_last_reset(&last_reset);
    let heartbeats = Heartbeats::new();
    let _reserved_outputs = board.reserved.hold_low()?;
    let components = &SETTINGS.components;
    let flood_inputs = components
        .flood
        .is_initialized()
        .then(|| FloodInputs::new(board.flood.0, board.flood.1))
        .transpose()
        .context("Failed to initialize flood alarm inputs")?;
    let initial_flood = flood_inputs
        .as_ref()
        .filter(|_| components.flood.is_running())
        .map(FloodInputs::read);
    let (early_relays, pump_pins) = if initial_flood.is_some() {
        (
            startup_pump_outputs(false, true, || board.pumps.open())?,
            None,
        )
    } else {
        (None, Some(board.pumps))
    };
    let (partition, nvs_alarm) = monitoring::nvs();
    let nvs_partition = partition.clone().map(NvsWorker::spawn).transpose()?;
    let pump_store = Pumps::open_store(nvs_partition.clone());
    let flood_latched = stored_flood_latch(&pump_store);
    let hold_off = flood_latched || stored_drained(&pump_store);
    let relays = match pump_pins {
        Some(pins) => {
            startup_pump_outputs(components.pumps.is_initialized(), hold_off, || pins.open())?
        }
        None => early_relays,
    };

    let barrel_relays = components
        .reservoir
        .is_initialized()
        .then(|| board.reservoir.open())
        .transpose()?;
    let temperature = sensors::temperature(board.temperature)?;
    let wifi_loop = network::wifi(board.modem, partition)?;
    let clock = Arc::new(
        SystemClock::new(SETTINGS.timezone, components.wifi.is_initialized())
            .context("Failed to start SNTP")?,
    );

    let (pump_events, pump_events_rx) = network::export_events();
    let pumps = Pumps::load(
        pump_store,
        flood_latched,
        Arc::clone(&clock),
        pump_events,
        initial_flood,
    );
    let store = Arc::new(InMemoryTelemetryStore::new());

    let lighting = Lighting::load(nvs_partition.clone())?;
    let (lighting_task, _idle_rgbw) = lighting.task(
        board.rgbw,
        Arc::clone(&clock),
        heartbeats.heartbeat(LoopName::Lighting),
    )?;
    let sump_light = SumpLight::new();
    let (sump_light_task, _idle_sump_light) =
        sump_light.task(board.sump_light, heartbeats.heartbeat(LoopName::SumpLight))?;

    let SensorBuses {
        i2c,
        _level_bus,
        levels,
        level_loop,
        floats,
        float_loop,
        float_feed,
    } = sensors::buses(board.i2c, board.level_i2c, &heartbeats)?;

    let calibration = sensors::calibration(nvs_partition.clone(), pumps.service.drained_feed())?;
    let heaters = Heaters::load(nvs_partition.clone())?;
    let (heater_task, _idle_ssr) = heaters.task(
        board.heaters,
        &store,
        float_feed.clone(),
        pumps.service.drained_feed(),
        heartbeats.heartbeat(LoopName::Heaters),
    )?;
    let co2 = Co2::load(nvs_partition.clone(), pumps.service.drained_feed());
    let (co2_task, _idle_co2_valve) = co2.task(
        board.co2,
        &store,
        Arc::clone(&clock),
        heartbeats.heartbeat(LoopName::Co2),
    );

    let (fill_events, fill_events_rx) = network::export_events();
    let reservoir = Reservoir::load(nvs_partition, Arc::clone(&clock), fill_events);

    let mut supervised: Vec<Arc<dyn Supervised + Send + Sync>> = Vec::new();
    if pumps.automated && relays.is_some() {
        supervised.push(pumps.service.clone());
    }
    if reservoir.automated {
        supervised.push(reservoir.service.clone());
    }

    let (pump_task, idle_relays) = pumps.task(
        relays,
        &levels,
        float_feed.clone(),
        reservoir.service.clone(),
        heartbeats.heartbeat(LoopName::Pumps),
    );
    let (reservoir_task, _idle_barrel_relays) = reservoir.task(
        barrel_relays,
        &levels,
        &store,
        &pumps,
        float_feed,
        heartbeats.heartbeat(LoopName::Reservoir),
    );
    let flood_watched = pumps.flood_watched();
    let flood_task = pumps.watch_flood(
        flood_inputs,
        idle_relays,
        reservoir.service.change_signal(),
        heartbeats.heartbeat(LoopName::Flood),
    );
    let analog = i2c.and_then(sensors::analog);
    let collector = if components.telemetry.is_initialized() {
        Some(
            TelemetryCollector::new(
                TelemetrySources {
                    temperature,
                    clock: Arc::clone(&clock),
                    health: EspSystemHealth::new(last_reset, heartbeats.slot()),
                    lighting: Arc::clone(&lighting.service),
                    levels: Arc::clone(&levels),
                    analog,
                    calibration: Arc::clone(&calibration),
                    heaters: Arc::clone(&heaters.service),
                    pumps: Arc::clone(&pumps.service),
                    reservoir: Arc::clone(&reservoir.service),
                    sump_light: Arc::clone(&sump_light.service),
                    co2: co2.status_source(),
                },
                Arc::clone(&store),
                TelemetryConfig {
                    target_celsius: SETTINGS.sensors.target_celsius,
                    ph_nominal_volts_per_ph: SETTINGS.sensors.ph.nominal_volts_per_ph,
                    level_stale: SETTINGS.pumps.timing.level_stale,
                    run_mode: aquarium_core::domain::metrics::RunMode::Normal,
                },
            )
            .with_drained(pumps.service.drained_feed())
            .with_storage_sources(vec![
                heaters.service.clone(),
                lighting.service.clone(),
                calibration.clone(),
                co2.service.clone(),
                pumps.service.clone(),
                reservoir.service.clone(),
            ]),
        )
    } else {
        None
    };

    let collector = match collector {
        Some(collector) if components.floats.is_initialized() => {
            Some(collector.with_floats(floats.clone()))
        }
        other => other,
    };
    let telemetry_loop = match (collector, components.telemetry.is_running()) {
        (Some(collector), true) => Some(sensors::sensor_task(
            collector,
            heartbeats.heartbeat(LoopName::Telemetry),
            Arc::clone(&lighting.republish),
            Arc::clone(&sump_light.republish),
            Arc::clone(&heaters.republish),
            Arc::clone(&pumps.republish),
            Arc::clone(&reservoir.republish),
            Arc::clone(&co2.republish),
        )),
        (Some(_), false) => {
            info!("Telemetry collector built but not sampling");
            None
        }
        (None, _) => None,
    };
    let export_loop = network::export(&store, pump_events_rx, fill_events_rx)?;
    let listener = if components.http.is_initialized() {
        Some(
            TcpListener::bind(("0.0.0.0", SETTINGS.http.port))
                .context("Failed to bind HTTP listener")?,
        )
    } else {
        None
    };

    if let Some(listener) = listener {
        if components.http.is_running() {
            let pump_service = Arc::clone(&pumps.service);
            network::spawn_http(listener, move |listener| {
                http::run(
                    listener,
                    store,
                    lighting.service,
                    calibration,
                    heaters.service,
                    pump_service,
                    reservoir.service,
                    sump_light.service,
                    co2.service,
                    network::http_config(),
                )
            })?;
        } else {
            info!("HTTP port bound but not serving");
        }
    }

    let health_loop = components.health.is_running().then(|| health_watch("main"));

    let expected: Vec<LoopName> = [
        (LoopName::Lighting, lighting_task.is_some()),
        (LoopName::SumpLight, sump_light_task.is_some()),
        (LoopName::Telemetry, telemetry_loop.is_some()),
        (LoopName::Levels, level_loop.is_some()),
        (LoopName::Floats, float_loop.is_some()),
        (LoopName::Heaters, heater_task.is_some()),
        (LoopName::Co2, co2_task.is_some()),
        (LoopName::Flood, flood_watched),
        (LoopName::Pumps, pump_task.is_some()),
        (LoopName::Reservoir, reservoir_task.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, running)| running.then_some(name))
    .collect();
    heartbeats.spawn(board.twdt, supervised, expected);
    tokio::join!(
        optional(lighting_task),
        optional(sump_light_task),
        optional(telemetry_loop),
        optional(level_loop),
        optional(float_loop),
        optional(export_loop),
        optional(heater_task),
        optional(co2_task),
        flood_task,
        optional(pump_task),
        optional(reservoir_task),
        optional(wifi_loop),
        optional(health_loop),
        optional(nvs_alarm),
    );

    Ok(())
}

fn optional<'a, T: 'a, F: Future<Output = T> + 'a>(
    task: Option<F>,
) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
    match task {
        Some(task) => Box::pin(async move {
            task.await;
        }),
        None => Box::pin(core::future::pending()),
    }
}
