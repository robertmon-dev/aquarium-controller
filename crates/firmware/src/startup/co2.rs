use std::future::Future;
use std::sync::Arc;

use anyhow::Context;
use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;
use aquarium_core::application::co2::{co2_loop, Co2Controller, Co2Service, Co2Timing};
use aquarium_core::ports::inbound::TelemetryQuery;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use tracing::{info, warn};

use aquarium_controller::adapters::outbound::nvs_co2::NvsCo2Store;
use aquarium_controller::adapters::outbound::relay::SolenoidRelayOutput;
use aquarium_controller::infrastructure::clock::SystemClock;

use super::control::Control;
use crate::board::Co2Pin;
use crate::SETTINGS;

pub(super) type Co2 = Control<Co2Service<NvsCo2Store>>;

impl Co2 {
    pub fn load(nvs_partition: Option<EspDefaultNvsPartition>) -> anyhow::Result<Self> {
        let components = &SETTINGS.components;
        let service = Co2Service::new(
            SETTINGS.co2.defaults,
            NvsCo2Store::new(nvs_partition).context("Failed to open the CO2 namespace in NVS")?,
        );
        let automated = components.co2.is_running() && components.telemetry.is_running();
        if components.co2.is_running() && !automated {
            warn!("CO2 control needs running telemetry, the solenoid stays closed");
        }

        Ok(Self::new(service, automated))
    }

    pub fn task(
        &self,
        pin: Co2Pin,
        store: &InMemoryTelemetryStore,
        clock: Arc<SystemClock>,
    ) -> anyhow::Result<(
        Option<impl Future<Output = ()>>,
        Option<SolenoidRelayOutput<'static>>,
    )> {
        let valve = pin.open()?;

        Ok(if self.automated {
            info!("CO2 control running");
            (
                Some(co2_loop(
                    Co2Controller::new(valve, Arc::clone(&self.service)),
                    store.subscribe(),
                    store.subscribe_ph(),
                    clock,
                    Co2Timing {
                        stale_check: SETTINGS.co2.stale_check,
                        snapshot_stale: SETTINGS.co2.snapshot_stale,
                        ph_stale: SETTINGS.co2.ph_stale,
                    },
                    self.service.change_signal(),
                    Arc::clone(&self.republish),
                    Arc::clone(&self.heartbeat),
                )),
                None,
            )
        } else {
            info!("CO2 solenoid relay held released but not controlled");
            (None, Some(valve))
        })
    }

    pub fn status_source(&self) -> Option<Arc<Co2Service<NvsCo2Store>>> {
        self.automated.then(|| Arc::clone(&self.service))
    }
}
