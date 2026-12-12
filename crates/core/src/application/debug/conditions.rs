use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::application::{DrainedFeed, FloatFeed};
use crate::domain::debug::DebugConditions;
use crate::domain::floats::FloatConditions;
use crate::ports::outbound::{FloodProbeSource, PhSample, TemperatureSample, WaterLevelSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DebugTiming {
    pub interval: Duration,
    pub level_stale: Duration,
    pub temperature_stale: Duration,
    pub ph_stale: Duration,
}

pub struct DebugSources<F, L> {
    pub flood: F,
    pub levels: L,
    pub floats: FloatFeed,
    pub drained: DrainedFeed,
    pub temperature: watch::Receiver<Option<TemperatureSample>>,
    pub cutoff_celsius: f32,
    pub ph: watch::Receiver<Option<PhSample>>,
    pub ph_floor: f32,
}

impl<F: FloodProbeSource, L: WaterLevelSource> DebugSources<F, L> {
    pub(super) fn read(&self, now: Instant, timing: &DebugTiming) -> DebugConditions {
        let fresh = |measured_at: Instant, stale: Duration| {
            now.saturating_duration_since(measured_at) < stale
        };
        let levels = self
            .levels
            .levels()
            .filter(|sample| fresh(sample.measured_at, timing.level_stale))
            .map(|sample| sample.levels);
        let temperature = (*self.temperature.borrow())
            .filter(|sample| fresh(sample.measured_at, timing.temperature_stale));
        let ph = (*self.ph.borrow())
            .filter(|sample| fresh(sample.measured_at, timing.ph_stale))
            .and_then(|sample| sample.ph);

        DebugConditions {
            flood: self.flood.probes(),
            levels,
            floats: FloatConditions::from_input(self.floats.input(now)),
            tank_celsius: temperature.and_then(|sample| sample.tank_celsius),
            sump_celsius: temperature.and_then(|sample| sample.sump_celsius),
            cutoff_celsius: self.cutoff_celsius,
            ph,
            ph_floor: self.ph_floor,
            system_drained: self.drained.get(),
        }
    }
}
