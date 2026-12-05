use std::sync::Arc;

use super::{safe, service};
use crate::domain::debug::DebugConditions;
use crate::domain::flood::FloodProbes;
use crate::domain::heater::HeatersStatus;
use crate::domain::metrics::LightingMetricsDto;
use crate::domain::pump::PumpsTelemetry;
use crate::domain::reservoir::ReservoirTelemetry;
use crate::domain::sump_light::SumpLightStatus;
use crate::ports::outbound::{
    HeaterStatusSource, LightingStatusSource, PumpStatusSource, ReservoirStatusSource,
    SumpLightStatusSource,
};

#[test]
fn control_sections_report_unavailable() {
    let (service, _) = service();
    let service = Arc::new(service);

    assert_eq!(service.heater_status(), HeatersStatus::UNAVAILABLE);
    assert_eq!(service.lighting_status(), LightingMetricsDto::UNAVAILABLE);
    assert_eq!(service.sump_light_status(), SumpLightStatus::UNAVAILABLE);
    assert_eq!(
        service.reservoir_telemetry(),
        ReservoirTelemetry::UNAVAILABLE
    );
    assert_eq!(service.pump_telemetry(), PumpsTelemetry::UNAVAILABLE);
    assert_eq!(service.last_top_off(), None);
}

#[test]
fn flood_status_reports_the_live_probes_without_a_latch() {
    let (service, _) = service();
    let probes = FloodProbes {
        reservoir: true,
        sump: false,
    };
    service.observe(DebugConditions {
        flood: Some(probes),
        ..safe()
    });

    let status = Arc::new(service).flood_status();

    assert_eq!(status.probes, Some(probes));
    assert!(!status.latched);
}
