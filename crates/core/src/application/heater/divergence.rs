use std::time::Duration;

use tokio::time::Instant;

use crate::ports::outbound::TemperatureSample;

const LOST_READINGS_TOLERANCE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
pub struct Divergence {
    pub celsius: f32,
    pub duration: Duration,
}

#[derive(Default)]
pub(super) enum DivergenceWatch {
    #[default]
    Clear,
    Pending {
        due: Instant,
        seen: Instant,
        overdue: bool,
    },
    Tripped,
}

impl DivergenceWatch {
    pub(super) fn tripped(&self) -> bool {
        matches!(self, Self::Tripped)
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Pending {
                due,
                overdue: false,
                ..
            } => Some(*due),
            _ => None,
        }
    }

    pub(super) fn interrupt(&mut self) {
        if matches!(self, Self::Pending { .. }) {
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
        if !return_confirmed {
            self.interrupt();
            return;
        }
        if let Self::Pending { seen, .. } = *self {
            if now.saturating_duration_since(seen) > LOST_READINGS_TOLERANCE {
                self.interrupt();
            }
        }
        let readings = sample
            .and_then(|sample| sample.tank_celsius.zip(sample.sump_celsius))
            .filter(|(tank, sump)| tank.is_finite() && sump.is_finite());
        let Some((tank, sump)) = readings else {
            if let Self::Pending { due, overdue, .. } = self {
                *overdue = now >= *due;
            }
            return;
        };
        let gap = (tank - sump).abs();
        match *self {
            Self::Tripped if gap <= config.celsius - 0.5 => {
                tracing::info!(tank, sump, "heater probes agree again");
                *self = Self::Clear;
            }
            Self::Clear if gap > config.celsius => {
                *self = Self::Pending {
                    due: now + config.duration,
                    seen: now,
                    overdue: false,
                };
            }
            Self::Pending { .. } if gap <= config.celsius => *self = Self::Clear,
            Self::Pending { due, .. } if now >= due => {
                tracing::warn!(
                    tank,
                    sump,
                    "heater probes disagree with the return pump running"
                );
                *self = Self::Tripped;
            }
            Self::Pending { due, .. } => {
                *self = Self::Pending {
                    due,
                    seen: now,
                    overdue: false,
                };
            }
            _ => {}
        }
    }
}
