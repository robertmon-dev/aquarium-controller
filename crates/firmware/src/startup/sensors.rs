use std::future::Future;
use std::sync::Arc;

use anyhow::Context;
use aquarium_controller::adapters::outbound::nvs_worker::NvsWorker;
use aquarium_core::adapters::outbound::memory::{InMemoryFloatStore, InMemoryWaterLevelStore};
use aquarium_core::application::supervision::Heartbeat;
use aquarium_core::application::{
    CalibrationService, DrainedFeed, FloatFeed, FloatSampler, TelemetryCollector,
    WaterLevelSampler,
};
use aquarium_core::domain::supervision::LoopName;
use aquarium_core::ports::outbound::{
    CalibrationSource, Clock, Co2StatusSource, FloatPins, FloatSink, HeaterStatusSource,
    LightingStatusSource, PhReader, PhSampleSink, ProbeVoltageSink, PumpStatusSource,
    ReservoirStatusSource, SumpLightStatusSource, SystemHealthProvider, TdsReader, TdsSampleSink,
    TelemetrySink, TemperatureReader, TemperatureSampleSink, WaterLevelPins, WaterLevelSink,
    WaterLevelSource,
};
use tokio::sync::Notify;
use tokio::time::MissedTickBehavior;
use tracing::info;

use aquarium_controller::adapters::outbound::ds18b20::Ds18b20Adapter;
use aquarium_controller::adapters::outbound::floats::FloatAdapter;
use aquarium_controller::adapters::outbound::i2c::ads1115::AnalogFrontEnd;
use aquarium_controller::adapters::outbound::i2c::shared::SharedI2c;
use aquarium_controller::adapters::outbound::nvs_calibration::NvsCalibration;
use aquarium_controller::adapters::outbound::temperature::TemperatureSource;
use aquarium_controller::adapters::outbound::xkc_y25::Xkc25Adapter;

use super::supervision::Heartbeats;
use crate::board::{
    analog_front_end, float_expander, level_expander, I2cBus, LevelBus, TemperaturePin, FLOAT_PINS,
    LEVEL_SENSOR_PINS,
};
use crate::SETTINGS;

pub(super) fn temperature(pin: TemperaturePin) -> anyhow::Result<TemperatureSource<'static>> {
    let components = &SETTINGS.components;
    Ok(if components.temperature.is_initialized() {
        let bus = pin.open()?;
        let adapter =
            Ds18b20Adapter::new(bus, SETTINGS.sensors.tank_rom, SETTINGS.sensors.sump_rom)
                .context("Failed to initialize DS18B20 sensors")?;

        if components.temperature.is_running() {
            info!("Temperature sensors ready");
            TemperatureSource::Ds18b20(adapter)
        } else {
            info!("Temperature initialized, then released");
            TemperatureSource::Disabled
        }
    } else {
        TemperatureSource::Disabled
    })
}

pub(super) fn analog(bus: SharedI2c<'static>) -> Option<AnalogFrontEnd<'static>> {
    let components = &SETTINGS.components;

    if components.ph.is_initialized() || components.tds.is_initialized() {
        let front_end = analog_front_end(
            bus,
            SETTINGS
                .sensors
                .analog
                .ph_channel
                .filter(|_| components.ph.is_running()),
            SETTINGS
                .sensors
                .analog
                .tds_channel
                .filter(|_| components.tds.is_running()),
        );

        info!(
            ph = components.ph.is_running(),
            tds = components.tds.is_running(),
            "ADS1115 front end ready"
        );

        Some(front_end)
    } else {
        None
    }
}

pub(super) struct SensorBuses<L, F> {
    pub i2c: Option<SharedI2c<'static>>,
    pub _level_bus: Option<SharedI2c<'static>>,
    pub levels: Arc<InMemoryWaterLevelStore>,
    pub level_loop: Option<L>,
    pub floats: Arc<InMemoryFloatStore>,
    pub float_loop: Option<F>,
    pub float_feed: FloatFeed,
}

pub(super) fn buses(
    i2c: I2cBus,
    level_bus: LevelBus,
    heartbeats: &Heartbeats,
) -> anyhow::Result<SensorBuses<impl Future<Output = ()>, impl Future<Output = ()>>> {
    let components = &SETTINGS.components;
    let needs_i2c = components.ph.is_initialized()
        || components.tds.is_initialized()
        || components.floats.is_initialized();
    let i2c = needs_i2c.then(|| i2c.open()).transpose()?;
    let level_bus = components
        .water_level
        .is_initialized()
        .then(|| level_bus.open())
        .transpose()?;

    let level_store = Arc::new(InMemoryWaterLevelStore::new());
    let level_loop = levels(
        level_bus.as_ref(),
        Arc::clone(&level_store),
        heartbeats.heartbeat(LoopName::Levels),
    );
    let float_store = Arc::new(InMemoryFloatStore::new());
    let float_loop = floats(
        i2c.as_ref(),
        Arc::clone(&float_store),
        heartbeats.heartbeat(LoopName::Floats),
    );
    let float_feed = if components.floats.is_running() {
        FloatFeed::new(float_store.subscribe(), SETTINGS.pumps.timing.level_stale)
    } else {
        FloatFeed::default()
    };

    Ok(SensorBuses {
        i2c,
        _level_bus: level_bus,
        levels: level_store,
        level_loop,
        floats: float_store,
        float_loop,
        float_feed,
    })
}

fn levels(
    i2c: Option<&SharedI2c<'static>>,
    levels: Arc<InMemoryWaterLevelStore>,
    heartbeat: Heartbeat,
) -> Option<impl Future<Output = ()>> {
    let components = &SETTINGS.components;
    let bus = i2c.filter(|_| components.water_level.is_initialized())?;
    let mut sampler = WaterLevelSampler::new(
        Xkc25Adapter::new(level_expander(bus.clone()), LEVEL_SENSOR_PINS),
        levels,
        SETTINGS.sensors.level.polarity,
        SETTINGS.sensors.level.filter,
        SETTINGS.pumps.timing.level_stale,
    );

    if components.water_level.is_running() {
        info!("Water level sensors ready");
        Some(level_task(sampler, heartbeat))
    } else {
        sampler.tick();
        info!("Water level inputs initialized but not sampling");
        None
    }
}

fn floats(
    i2c: Option<&SharedI2c<'static>>,
    floats: Arc<InMemoryFloatStore>,
    heartbeat: Heartbeat,
) -> Option<impl Future<Output = ()>> {
    let components = &SETTINGS.components;
    let bus = i2c.filter(|_| components.floats.is_initialized())?;
    let settings = &SETTINGS.sensors.floats;
    let mut sampler = FloatSampler::new(
        FloatAdapter::new(float_expander(bus.clone()), FLOAT_PINS),
        floats,
        settings.polarity,
        settings.filter,
        SETTINGS.pumps.timing.level_stale,
    );

    if components.floats.is_running() {
        info!("Float switches ready");
        Some(float_task(sampler, heartbeat))
    } else {
        sampler.tick();
        info!("Float inputs initialized but not sampling");
        None
    }
}

async fn float_task<P: FloatPins, S: FloatSink>(
    mut sampler: FloatSampler<P, S>,
    heartbeat: Heartbeat,
) {
    let mut ticker = tokio::time::interval(SETTINGS.sensors.floats.poll_interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        heartbeat.beat();
        sampler.tick();
    }
}

pub(super) fn calibration(
    nvs_partition: Option<NvsWorker>,
    drained: DrainedFeed,
) -> anyhow::Result<Arc<CalibrationService<NvsCalibration>>> {
    let calibration = Arc::new(
        CalibrationService::new(
            SETTINGS.sensors.calibration,
            NvsCalibration::new(nvs_partition)
                .context("Failed to open the calibration namespace in NVS")?,
        )
        .with_drained(drained),
    );

    let active = calibration.calibration();
    info!(
        makeup_tank_celsius = active.value.makeup_tank_celsius,
        tds_factor = active.value.tds_factor,
        ph_trusted = active.ph_trusted,
        tds_trusted = active.tds_trusted,
        "Calibration settings"
    );
    Ok(calibration)
}

async fn level_task<P, S>(mut sampler: WaterLevelSampler<P, S>, heartbeat: Heartbeat)
where
    P: WaterLevelPins,
    S: WaterLevelSink,
{
    let mut ticker = tokio::time::interval(SETTINGS.sensors.level.poll_interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        heartbeat.beat();
        sampler.tick();
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) async fn sensor_task<R, C, H, S, O, W, A, K, T, P, V, U, G>(
    mut collector: TelemetryCollector<R, C, H, S, O, W, A, K, T, P, V, U, G>,
    heartbeat: Heartbeat,
    lighting_changed: Arc<Notify>,
    sump_light_changed: Arc<Notify>,
    heaters_changed: Arc<Notify>,
    pumps_changed: Arc<Notify>,
    reservoir_changed: Arc<Notify>,
    co2_changed: Arc<Notify>,
) where
    R: TemperatureReader,
    C: Clock,
    H: SystemHealthProvider,
    S: TelemetrySink + ProbeVoltageSink + TemperatureSampleSink + TdsSampleSink + PhSampleSink,
    O: LightingStatusSource,
    W: WaterLevelSource,
    A: PhReader + TdsReader,
    K: CalibrationSource,
    T: HeaterStatusSource,
    P: PumpStatusSource,
    V: ReservoirStatusSource,
    U: SumpLightStatusSource,
    G: Co2StatusSource,
{
    let mut ticker = tokio::time::interval(SETTINGS.sensors.read_interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = ticker.tick() => collector.sample().await,
            _ = lighting_changed.notified() => collector.republish(),
            _ = sump_light_changed.notified() => collector.republish(),
            _ = heaters_changed.notified() => collector.republish(),
            _ = pumps_changed.notified() => collector.republish(),
            _ = reservoir_changed.notified() => collector.republish(),
            _ = co2_changed.notified() => collector.republish(),
        }
        heartbeat.beat();
    }
}
