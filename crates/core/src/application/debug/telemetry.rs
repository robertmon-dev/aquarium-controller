use std::sync::Arc;

use super::DebugOutputs;
use crate::domain::flood::FloodStatus;
use crate::domain::heater::HeatersStatus;
use crate::domain::metrics::LightingMetricsDto;
use crate::domain::pump::{OperationRecord, PumpsTelemetry};
use crate::domain::reservoir::ReservoirTelemetry;
use crate::domain::sump_light::SumpLightStatus;
use crate::ports::outbound::{
    DebugHardware, HeaterStatusSource, LightingStatusSource, PumpStatusSource,
    ReservoirStatusSource, SumpLightStatusSource,
};

impl<W: DebugHardware> PumpStatusSource for DebugOutputs<W> {
    fn flood_status(&self) -> FloodStatus {
        FloodStatus {
            probes: self.lock().conditions.flood,
            latched: false,
        }
    }

    fn pump_telemetry(&self) -> PumpsTelemetry {
        PumpsTelemetry::UNAVAILABLE
    }

    fn last_top_off(&self) -> Option<OperationRecord> {
        None
    }
}

impl<W: DebugHardware> ReservoirStatusSource for DebugOutputs<W> {
    fn reservoir_telemetry(&self) -> ReservoirTelemetry {
        ReservoirTelemetry::UNAVAILABLE
    }
}

impl<W: DebugHardware> HeaterStatusSource for Arc<DebugOutputs<W>> {
    fn heater_status(&self) -> HeatersStatus {
        HeatersStatus::UNAVAILABLE
    }
}

impl<W: DebugHardware> LightingStatusSource for Arc<DebugOutputs<W>> {
    fn lighting_status(&self) -> LightingMetricsDto {
        LightingMetricsDto::UNAVAILABLE
    }
}

impl<W: DebugHardware> SumpLightStatusSource for Arc<DebugOutputs<W>> {
    fn sump_light_status(&self) -> SumpLightStatus {
        SumpLightStatus::UNAVAILABLE
    }
}
