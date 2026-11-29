use std::time::Duration;

use tokio::time::Instant;

use crate::domain::co2::PH_RESET_MARGIN;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PhTrip {
    counted: Duration,
    below_since: Option<Instant>,
}

impl PhTrip {
    pub(super) fn update(
        &mut self,
        ph: Option<f32>,
        floor: f32,
        trip: Duration,
        now: Instant,
    ) -> bool {
        match ph {
            Some(ph) if ph < floor => {
                self.below_since.get_or_insert(now);
            }
            Some(ph) if ph < floor + PH_RESET_MARGIN => {}
            Some(_) => self.reset(),
            None => {
                if let Some(since) = self.below_since.take() {
                    self.counted += now.saturating_duration_since(since);
                }
            }
        }

        self.elapsed(now) >= trip
    }

    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    fn elapsed(&self, now: Instant) -> Duration {
        self.counted
            + self
                .below_since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }
}
