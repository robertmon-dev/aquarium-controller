use std::sync::Arc;

use tokio::time::Instant;

use super::Co2Service;
use crate::domain::co2::{window, Co2Fault, LocalTime};
use crate::ports::outbound::{Co2Persistence, Co2Valve};

pub struct Co2Controller<V, P> {
    valve: V,
    pub(super) service: Arc<Co2Service<P>>,
    level: bool,
    uncertain: bool,
    primed: bool,
    fault: Option<Co2Fault>,
}

impl<V: Co2Valve, P: Co2Persistence> Co2Controller<V, P> {
    pub fn new(valve: V, service: Arc<Co2Service<P>>) -> Self {
        Self {
            valve,
            service,
            level: false,
            uncertain: false,
            primed: false,
            fault: None,
        }
    }

    pub fn tick(&mut self, time: Option<LocalTime>, now: Instant) -> bool {
        let decision = self.service.decide(time, now);
        self.drive(decision.open);

        let today = time
            .filter(|time| (1..=12).contains(&time.month))
            .map(|time| window(time.month, &self.service.settings()));

        self.service.record(
            self.level || self.uncertain,
            decision.reason,
            self.fault,
            today,
            now,
        )
    }

    pub fn retrying(&self) -> bool {
        self.uncertain
    }

    fn drive(&mut self, open: bool) {
        if self.primed && !self.uncertain && open == self.level {
            self.fault = None;
            return;
        }

        self.primed = true;

        match self.write(open) {
            Ok(()) => self.fault = None,
            Err(reason) => {
                tracing::error!(open, reason, "CO2 valve output failed");
                self.fault = Some(Co2Fault::OutputError);

                if open {
                    if let Err(reason) = self.write(false) {
                        tracing::error!(reason, "CO2 valve could not be forced closed");
                    }
                }
            }
        }
    }

    fn write(&mut self, open: bool) -> Result<(), &'static str> {
        match self.valve.set(open) {
            Ok(()) => {
                self.level = open;
                self.uncertain = false;
                Ok(())
            }
            Err(reason) => {
                self.uncertain |= !open;
                Err(reason)
            }
        }
    }
}
