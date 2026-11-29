use std::time::Duration;

use tokio::time::Instant;

use super::Co2Observation;
use crate::domain::co2::PH_RESET_MARGIN;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PhTrip {
    counted: Duration,
    below_since: Option<Instant>,
}

impl PhTrip {
    pub(super) fn observe(
        &mut self,
        previous: Option<Co2Observation>,
        current: Co2Observation,
        floor: f32,
        trip: Duration,
        now: Instant,
    ) -> Option<(f32, Instant)> {
        let ph = current.conditions_at(now).ph;
        let previous_trip = previous.and_then(|reading| {
            let end = reading.ph_valid_until?;
            let start = self.below_since?;
            let deadline = start + trip.saturating_sub(self.counted);

            if end < now {
                self.pause(end);
            }

            (deadline <= end.min(now)).then_some((reading.conditions.ph?, deadline))
        });

        let tripped = self.update(ph, floor, trip, now);
        match previous_trip {
            Some((_, at)) if at < now => previous_trip,
            _ => ph.filter(|_| tripped).map(|ph| (ph, now)).or(previous_trip),
        }
    }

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
            None => self.pause(now),
        }

        self.elapsed(now) >= trip
    }

    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    fn pause(&mut self, at: Instant) {
        if let Some(start) = self.below_since.take() {
            self.counted += at.saturating_duration_since(start);
        }
    }

    fn elapsed(&self, now: Instant) -> Duration {
        self.counted
            + self
                .below_since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }
}
