mod control;
mod controller;
mod latch;
mod observation;
mod run;
mod state;

#[cfg(test)]
mod tests;

pub use controller::Co2Controller;
pub use observation::Co2Observation;
pub use run::{co2_loop, Co2Timing};

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

use self::state::{Report, State, StoredOverride};
use crate::domain::co2::{
    blocker, decide, validate_override, Co2Fault, Co2Lockout, Co2Mode, Co2OverrideState, Co2Reason,
    Co2Settings, Co2SettingsPatch, Co2StatusDto, Co2Window, Decision, LocalTime, PhLatch,
};
use crate::ports::inbound::{Co2LatchError, Co2OverrideError, Co2SettingsError};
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

    pub fn apply_settings(&self, patch: Co2SettingsPatch) -> Result<Co2Settings, Co2SettingsError> {
        let candidate = {
            let mut state = self.lock();
            let candidate = patch.merge_onto(state.settings);

            candidate.validate().map_err(Co2SettingsError::Invalid)?;
            self.persistence
                .store_settings(&candidate)
                .map_err(Co2SettingsError::NotPersisted)?;

            state.settings = candidate;
            candidate
        };

        self.notify.notify_one();

        Ok(candidate)
    }

    pub fn observe(&self, observation: Co2Observation, now: Instant, epoch_s: Option<u64>) {
        let mut state = self.lock();
        state.observation = Some(observation);

        let ph = observation.conditions_at(now).ph;
        let counted_until = match (ph, observation.ph_valid_until) {
            (None, Some(expired_at)) => expired_at.min(now),
            _ => now,
        };
        let floor = state.settings.ph_floor;
        let trip = Duration::from_secs(u64::from(state.settings.ph_trip_s));
        let tripped = state.trip.update(ph, floor, trip, counted_until);

        if let Some(ph) = ph.filter(|_| tripped && state.lockout.ph_latch.is_none()) {
            state.lockout.ph_latch = Some(PhLatch {
                tripped_at_epoch_s: epoch_s,
                ph,
            });
            state.lockout_unsaved = true;
            tracing::warn!(ph, "CO2 closed by the pH latch");
        }

        if !state.lockout_unsaved {
            return;
        }

        let lockout = state.lockout;

        if let Err(reason) = self.commit_lockout(&mut state, lockout) {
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
        now: Instant,
    ) -> bool {
        let mut state = self.lock();
        let forced = state.live_override(now).map(|forced| forced.state);
        let next = Report {
            open,
            reason,
            fault,
            window,
            mode: Co2Mode::from_override(forced),
            ph_latched: state.lockout.ph_latch.is_some(),
        };

        state.report.replace(next) != Some(next)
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

    pub fn set_lock(&self, locked: bool) -> Result<Co2StatusDto, &'static str> {
        let now = Instant::now();
        let status = {
            let mut state = self.lock();
            let lockout = Co2Lockout {
                manual_lock: locked,
                ..state.lockout
            };

            if locked && !state.lockout.manual_lock {
                state.lockout = lockout;
                state.lockout_unsaved = true;
            }

            if let Err(reason) = self.commit_lockout(&mut state, lockout) {
                drop(state);
                self.notify.notify_one();
                return Err(reason);
            }
            state.status(now)
        };

        self.notify.notify_one();

        Ok(status)
    }

    pub fn clear_ph_latch(&self) -> Result<Co2StatusDto, Co2LatchError> {
        let now = Instant::now();
        let status = {
            let mut state = self.lock();

            if state.lockout.ph_latch.is_none() {
                return Ok(state.status(now));
            }

            match state.conditions_at(now).ph {
                None => return Err(Co2LatchError::Blocked(Co2Reason::PhUnavailable)),
                Some(ph) if ph < state.settings.ph_floor => {
                    return Err(Co2LatchError::Blocked(Co2Reason::PhLow));
                }
                Some(_) => {}
            }

            let lockout = Co2Lockout {
                ph_latch: None,
                ..state.lockout
            };
            self.commit_lockout(&mut state, lockout)
                .map_err(Co2LatchError::NotPersisted)?;

            state.trip.reset();
            state.status(now)
        };

        self.notify.notify_one();

        Ok(status)
    }

    fn commit_lockout(&self, state: &mut State, lockout: Co2Lockout) -> Result<(), &'static str> {
        self.persistence.store_lockout(&lockout)?;
        state.lockout = lockout;
        state.lockout_unsaved = false;

        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("CO2 mutex poisoned")
    }
}
