mod latch;
mod observation;
mod state;

#[cfg(test)]
mod tests;

pub use observation::Co2Observation;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

use self::state::{Output, State, StoredOverride};
use crate::domain::co2::{
    blocker, decide, validate_override, Co2Fault, Co2Lockout, Co2OverrideState, Co2Reason,
    Co2Settings, Co2StatusDto, Co2Window, Decision, LocalTime, PhLatch,
};
use crate::ports::inbound::Co2OverrideError;
use crate::ports::outbound::Co2Persistence;

pub struct Co2Service<P> {
    state: Mutex<State>,
    persistence: P,
    notify: Arc<Notify>,
}

impl<P: Co2Persistence> Co2Service<P> {
    pub fn new(defaults: Co2Settings, persistence: P) -> Self {
        let mut lockout = match persistence.load_lockout() {
            Ok(stored) => stored.unwrap_or_default(),
            Err(reason) => {
                tracing::error!(reason, "CO2 lockout unreadable, starting manually locked");
                Co2Lockout::SAFE
            }
        };

        let settings = persistence
            .load_settings()
            .and_then(|stored| match stored {
                Some(stored) => stored.validate().map(|()| stored),
                None => Ok(defaults),
            })
            .unwrap_or_else(|reason| {
                tracing::error!(
                    reason,
                    "CO2 settings unusable, starting on the defaults and manually locked"
                );
                lockout.manual_lock = true;
                defaults
            });

        Self {
            state: Mutex::new(State::new(settings, lockout)),
            persistence,
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn change_signal(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }

    pub fn status(&self) -> Co2StatusDto {
        self.lock().status(Instant::now())
    }

    pub fn settings(&self) -> Co2Settings {
        self.lock().settings
    }

    pub fn observe(&self, observation: Co2Observation, now: Instant, epoch_s: Option<u64>) {
        let mut state = self.lock();
        state.observation = Some(observation);

        let ph = observation.conditions_at(now).ph;
        let floor = state.settings.ph_floor;
        let trip = Duration::from_secs(u64::from(state.settings.ph_trip_s));
        let tripped = state.trip.update(ph, floor, trip, now);

        let Some(ph) = ph.filter(|_| tripped && state.lockout.ph_latch.is_none()) else {
            return;
        };

        state.lockout.ph_latch = Some(PhLatch {
            tripped_at_epoch_s: epoch_s,
            ph,
        });
        tracing::warn!(ph, "CO2 closed by the pH latch");

        if let Err(reason) = self.persistence.store_lockout(&state.lockout) {
            tracing::error!(reason, "CO2 pH latch not persisted, holding it in RAM");
        }
    }

    pub fn decide(&self, time: Option<LocalTime>, now: Instant) -> Decision {
        let mut state = self.lock();
        let forced = state.live_override(now).map(|forced| forced.state);

        decide(
            time,
            &state.settings,
            &state.lockout,
            &state.conditions_at(now),
            forced,
        )
    }

    pub fn record(
        &self,
        open: bool,
        reason: Option<Co2Reason>,
        fault: Option<Co2Fault>,
        window: Option<Co2Window>,
    ) -> bool {
        let mut state = self.lock();
        let next = Output {
            open,
            reason,
            fault,
        };
        let previous = state.output.replace(next);
        let previous_window = std::mem::replace(&mut state.window, window);

        previous != Some(next) || previous_window != window
    }

    pub fn set_override(
        &self,
        forced: Co2OverrideState,
        duration_s: u32,
    ) -> Result<Co2StatusDto, Co2OverrideError> {
        validate_override(duration_s).map_err(Co2OverrideError::Invalid)?;

        let now = Instant::now();
        let status = {
            let mut state = self.lock();
            let blocked = match forced {
                Co2OverrideState::On => blocker(&state.lockout, &state.conditions_at(now)),
                Co2OverrideState::Off => None,
            };

            if let Some(reason) = blocked {
                return Err(Co2OverrideError::Blocked(reason));
            }

            state.forced = Some(StoredOverride {
                state: forced,
                expires_at: now + Duration::from_secs(u64::from(duration_s)),
            });
            state.status(now)
        };

        self.notify.notify_one();

        Ok(status)
    }

    pub fn clear_override(&self) {
        self.lock().forced = None;
        self.notify.notify_one();
    }

    pub fn next_override_expiry(&self) -> Option<Instant> {
        self.lock()
            .live_override(Instant::now())
            .map(|forced| forced.expires_at)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("CO2 mutex poisoned")
    }
}
