use tokio::time::Instant;

use crate::domain::co2::Co2Conditions;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Co2Observation {
    pub conditions: Co2Conditions,
    pub snapshot_valid_until: Option<Instant>,
    pub ph_valid_until: Option<Instant>,
}

impl Co2Observation {
    pub fn conditions_at(&self, now: Instant) -> Co2Conditions {
        let valid = |until: Option<Instant>| until.is_some_and(|until| now < until);

        Co2Conditions {
            ph: self.conditions.ph.filter(|_| valid(self.ph_valid_until)),
            snapshot_fresh: self.conditions.snapshot_fresh && valid(self.snapshot_valid_until),
            ..self.conditions
        }
    }
}
