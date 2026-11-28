use std::time::Duration;

use tokio::time::Instant;

use crate::domain::co2::PH_RESET_MARGIN;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PhTrip {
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
            _ => self.below_since = None,
        }

        self.below_since
            .is_some_and(|since| now.saturating_duration_since(since) >= trip)
    }

    pub(super) fn reset(&mut self) {
        self.below_since = None;
    }
}
