use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use aquarium_controller::adapters::outbound::flood::FloodInputs;
use aquarium_controller::adapters::outbound::nvs_heater::NvsHeaterSettings;
use aquarium_controller::adapters::outbound::nvs_pump::NvsPumpStore;
use aquarium_controller::adapters::outbound::nvs_reservoir::NvsReservoirStore;
use aquarium_controller::adapters::outbound::nvs_worker::NvsWorker;
use aquarium_controller::adapters::outbound::pump_storage::PumpStorage;
use aquarium_controller::adapters::outbound::relay::{
    Contact, RelayOutputs, ReservoirRelayOutputs,
};
use aquarium_controller::adapters::outbound::reservoir_storage::ReservoirStorage;
use aquarium_controller::adapters::outbound::ssr::SsrOutputs;
use aquarium_controller::infrastructure::clock::SystemClock;
use aquarium_core::adapters::outbound::memory::{InMemoryTelemetryStore, InMemoryWaterLevelStore};
use aquarium_core::adapters::outbound::unavailable::UnavailablePumpStore;
use aquarium_core::application::heater::HeaterInputs;
use aquarium_core::application::supervision::Heartbeat;
use aquarium_core::application::{
    heater_loop, pump_loop, reservoir_loop, HeaterController, HeaterService, PumpController,
    PumpService, ReservoirController, ReservoirService,
};
use aquarium_core::application::{DrainedFeed, FloatFeed};
use aquarium_core::domain::flood::FloodProbes;
use aquarium_core::domain::pump::OperationEvent;
use aquarium_core::domain::reservoir::FillEvent;
use aquarium_core::ports::inbound::TelemetryQuery;
use aquarium_core::ports::outbound::{BarrelOffConfirmation, PumpStatusSource};
use tokio::sync::{mpsc::UnboundedSender, Notify};
use tokio::time::sleep;
use tracing::{error, info};

use crate::board::HeaterPins;
use crate::SETTINGS;

pub(super) const FLOOD_POLL: Duration = Duration::from_millis(100);

pub(super) struct Control<S> {
    pub service: Arc<S>,
    pub automated: bool,
    pub republish: Arc<Notify>,
}

impl<S> Control<S> {
    pub(super) fn new(service: S, automated: bool) -> Self {
        Self {
            service: Arc::new(service),
            automated,
            republish: Arc::new(Notify::new()),
        }
    }
}

pub(super) type Heaters = Control<HeaterService<NvsHeaterSettings>>;
pub(super) type Pumps = Control<PumpService<PumpStorage, Arc<SystemClock>>>;
pub(super) type Reservoir = Control<ReservoirService<ReservoirStorage, Arc<SystemClock>>>;

impl Heaters {
    pub fn load(nvs_partition: Option<NvsWorker>) -> anyhow::Result<Self> {
        let service = HeaterService::new(
            SETTINGS.heaters.defaults,
            NvsHeaterSettings::new(nvs_partition)
                .context("Failed to open the heater namespace in NVS")?,
        );
        Ok(Self::new(service, SETTINGS.components.heaters.is_running()))
    }

    pub fn task(
        &self,
        pins: HeaterPins,
        store: &InMemoryTelemetryStore,
        floats: FloatFeed,
        drained: DrainedFeed,
        heartbeat: Heartbeat,
    ) -> anyhow::Result<(
        Option<impl Future<Output = ()>>,
        Option<SsrOutputs<'static>>,
    )> {
        let ssr = SETTINGS
            .components
            .heaters
            .is_initialized()
            .then(|| pins.open())
            .transpose()?;
        Ok(match (ssr, self.automated) {
            (Some(outputs), true) => {
                info!("Heater control running");
                (
                    Some(heater_loop(
                        HeaterController::new(outputs, Arc::clone(&self.service))
                            .with_floats(floats)
                            .with_drained(drained),
                        HeaterInputs {
                            temperatures: store.subscribe_temperature(),
                            snapshots: store.subscribe(),
                        },
                        SETTINGS.heaters.divergence,
                        self.service.change_signal(),
                        Arc::clone(&self.republish),
                        SETTINGS.heaters.watchdog,
                        heartbeat,
                    )),
                    None,
                )
            }
            (Some(outputs), false) => {
                info!("Heater outputs held low but not controlled");
                (None, Some(outputs))
            }
            (None, _) => (None, None),
        })
    }
}

impl Pumps {
    pub fn open_store(nvs_partition: Option<NvsWorker>) -> PumpStorage {
        let nvs = nvs_partition.and_then(|partition| {
            NvsPumpStore::new(partition)
                .map_err(|error| {
                    error!(%error, "Pump NVS namespace unavailable, pump automation disabled");
                })
                .ok()
        });
        nvs.map_or(
            PumpStorage::Unavailable(UnavailablePumpStore {
                flood_enabled: SETTINGS.components.flood.is_running(),
            }),
            PumpStorage::Nvs,
        )
    }

    pub fn load(
        store: PumpStorage,
        flood_latched: bool,
        clock: Arc<SystemClock>,
        pump_events: Option<UnboundedSender<OperationEvent>>,
        initial_flood: Option<FloodProbes>,
    ) -> Self {
        let pumps_automated =
            SETTINGS.components.pumps.is_running() && matches!(store, PumpStorage::Nvs(_));
        let pumps = PumpService::with_flood_latch(
            SETTINGS.pumps.defaults.clone(),
            store,
            clock,
            pump_events,
            flood_latched,
        )
        .with_control_running(pumps_automated);
        if let Some(probes) = initial_flood {
            pumps.observe_flood(probes);
        }
        Self::new(pumps, pumps_automated)
    }

    pub fn task(
        &self,
        relays: Option<RelayOutputs<'static>>,
        levels: &InMemoryWaterLevelStore,
        floats: FloatFeed,
        barrel: Arc<dyn BarrelOffConfirmation + Send + Sync>,
        heartbeat: Heartbeat,
    ) -> (
        Option<impl Future<Output = ()>>,
        Option<RelayOutputs<'static>>,
    ) {
        match (relays, self.automated) {
            (Some(outputs), true) => {
                info!("Pump control running");
                (
                    Some(pump_loop(
                        PumpController::new(
                            outputs,
                            Arc::clone(&self.service),
                            SETTINGS.pumps.timing,
                        )
                        .with_floats(floats)
                        .with_barrel(barrel),
                        levels.subscribe(),
                        self.service.change_signal(),
                        Arc::clone(&self.republish),
                        SETTINGS.pumps.timing,
                        heartbeat,
                    )),
                    None,
                )
            }
            (Some(outputs), false) => {
                info!("Pump automation disabled");
                (None, Some(outputs))
            }
            (None, _) => (None, None),
        }
    }

    pub fn flood_watched(&self) -> bool {
        SETTINGS.components.flood.is_running() || self.service.flood_status().latched
    }

    pub async fn watch_flood(
        &self,
        flood_inputs: Option<FloodInputs<'_>>,
        idle_relays: Option<RelayOutputs<'_>>,
        reservoir_changed: Arc<Notify>,
        heartbeat: Heartbeat,
    ) {
        let components = &SETTINGS.components;
        let pumps = &self.service;
        let mut idle = idle_relays
            .map(|outputs| PumpController::new(outputs, Arc::clone(pumps), SETTINGS.pumps.timing));
        if !self.flood_watched() {
            return std::future::pending::<()>().await;
        }
        let mut previous = None;
        loop {
            heartbeat.beat();
            if let Some(inputs) = flood_inputs
                .as_ref()
                .filter(|_| components.flood.is_running())
            {
                pumps.observe_flood(inputs.read());
            }
            let status = pumps.flood_status();
            let mut changed = previous != Some(status);
            if let Some(controller) = &mut idle {
                changed |= controller.tick_flood_only(
                    status.latched,
                    SETTINGS
                        .pumps
                        .contacts
                        .map(|contact| contact == Contact::NormallyClosed),
                );
            }
            if changed {
                self.republish.notify_one();
                reservoir_changed.notify_one();
                previous = Some(status);
            }
            sleep(FLOOD_POLL).await;
        }
    }
}

impl Reservoir {
    pub fn load(
        nvs_partition: Option<NvsWorker>,
        clock: Arc<SystemClock>,
        fill_events: Option<UnboundedSender<FillEvent>>,
    ) -> Self {
        let components = &SETTINGS.components;
        let reservoir_nvs =
        nvs_partition.and_then(|partition| match NvsReservoirStore::new(partition) {
            Ok(store) => Some(store),
            Err(error) => {
                error!(%error, "Reservoir NVS namespace unavailable, barrel relays held released");
                None
            }
        });
        let reservoir_automated = components.reservoir.is_running()
            && reservoir_nvs.is_some()
            && components.water_level.is_running()
            && components.tds.is_running()
            && components.telemetry.is_running();
        let reservoir = ReservoirService::new(
            SETTINGS.reservoir.defaults,
            reservoir_nvs.map_or(ReservoirStorage::Unavailable, ReservoirStorage::Nvs),
            clock,
            fill_events,
            SETTINGS.reservoir.timing,
        );
        Self::new(reservoir, reservoir_automated)
    }

    pub fn task(
        &self,
        barrel_relays: Option<ReservoirRelayOutputs<'static>>,
        levels: &InMemoryWaterLevelStore,
        store: &InMemoryTelemetryStore,
        pumps: &Pumps,
        floats: FloatFeed,
        heartbeat: Heartbeat,
    ) -> (
        Option<impl Future<Output = ()>>,
        Option<ReservoirRelayOutputs<'static>>,
    ) {
        match (barrel_relays, self.automated) {
            (Some(outputs), true) => {
                info!("Barrel control running");
                (
                    Some(reservoir_loop(
                        ReservoirController::new(
                            outputs,
                            Arc::clone(&self.service),
                            SETTINGS.reservoir.timing,
                        )
                        .with_floats(floats),
                        levels.subscribe(),
                        store.subscribe_tds(),
                        Arc::clone(&pumps.service),
                        pumps.automated.then(|| Arc::clone(&pumps.service)),
                        self.service.change_signal(),
                        Arc::clone(&self.republish),
                        SETTINGS.reservoir.timing,
                        heartbeat,
                    )),
                    None,
                )
            }
            (Some(outputs), false) => {
                info!("Barrel relays held released but not controlled");
                (None, Some(outputs))
            }
            (None, _) => (None, None),
        }
    }
}
