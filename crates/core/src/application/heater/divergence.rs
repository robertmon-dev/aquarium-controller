use std::time::Duration;

use tokio::time::Instant;

use crate::ports::outbound::TemperatureSample;

#[derive(Clone, Copy, Debug)]
pub struct Divergence {
    pub celsius: f32,
    pub duration: Duration,
}

#[derive(Default)]
pub(super) enum DivergenceWatch {
    #[default]
    Clear,
    Pending(Instant),
    Tripped,
}

impl DivergenceWatch {
    pub(super) fn tripped(&self) -> bool {
        matches!(self, Self::Tripped)
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Pending(at) => Some(*at),
            _ => None,
        }
    }

    pub(super) fn interrupt(&mut self) {
        if matches!(self, Self::Pending(_)) {
            *self = Self::Clear;
        }
    }

    pub(super) fn update(
        &mut self,
        config: Divergence,
        sample: Option<&TemperatureSample>,
        return_confirmed: bool,
        now: Instant,
    ) {
        let readings = sample.and_then(|sample| sample.tank_celsius.zip(sample.sump_celsius));
        if let Some((tank, sump)) =
            readings.filter(|(tank, sump)| return_confirmed && tank.is_finite() && sump.is_finite())
        {
            let gap = (tank - sump).abs();
            match *self {
                Self::Tripped if gap <= config.celsius - 0.5 => {
                    tracing::info!(tank, sump, "heater probes agree again");
                    *self = Self::Clear;
                }
                Self::Clear if gap > config.celsius => *self = Self::Pending(now + config.duration),
                Self::Pending(_) if gap <= config.celsius => *self = Self::Clear,
                Self::Pending(at) if now >= at => {
                    tracing::warn!(
                        tank,
                        sump,
                        "heater probes disagree with the return pump running"
                    );
                    *self = Self::Tripped;
                }
                _ => {}
            }
        } else {
            self.interrupt();
        }
    }
}
