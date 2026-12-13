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
use crate::application::drained::DrainedFeed;
use crate::application::stored_record::StoredRecord;
use crate::domain::co2::{
    blocker, decide, validate_override, Co2Fault, Co2Lockout, Co2Mode, Co2OverrideState, Co2Reason,
    Co2Settings, Co2SettingsPatch, Co2StatusDto, Co2Window, Decision, LocalTime, PhLatch,
};
use crate::domain::storage::StorageFault;
use crate::ports::inbound::{Co2LatchError, Co2OverrideError, Co2SettingsError};
use crate::ports::outbound::{Co2Persistence, RecordError, StorageFaultSource};
use crate::protocol::settings_record::{CO2_LOCKOUT_RECORD_KEY, CO2_SETTINGS_RECORD_KEY};

pub struct Co2Service<P> {
    state: Mutex<State>,
    persistence: P,
    notify: Arc<Notify>,
}

impl<P: Co2Persistence> StorageFaultSource for Co2Service<P> {
    fn storage_faults(&self) -> Vec<StorageFault> {
        let state = self.lock();
        [
            (CO2_SETTINGS_RECORD_KEY, state.settings.fault()),
            (CO2_LOCKOUT_RECORD_KEY, state.lockout.fault()),
        ]
        .into_iter()
        .filter_map(|(record, fault)| {
            Some(StorageFault {
                record,
                fault: fault?,
            })
        })
        .collect()
    }
}

impl<P: Co2Persistence> Co2Service<P> {
    pub fn new(defaults: Co2Settings, persistence: P) -> Self {
        let loaded_settings = load_valid_settings(&persistence);
        let loaded_lockout = persistence.load_lockout();

        if let Err(error) = &loaded_lockout {
            tracing::error!(
                reason = error.reason(),
                "CO2 lockout not loaded, starting manually locked"
            );
        }
        if let Err(error) = &loaded_settings {
            tracing::error!(
                reason = error.reason(),
                "CO2 settings not loaded, starting on the defaults and manually locked"
            );
        }

        let settings = StoredRecord::restore(loaded_settings, defaults, defaults);
        let lockout =
            StoredRecord::restore(loaded_lockout, Co2Lockout::default(), Co2Lockout::SAFE);

        let mut state = State::new(settings, lockout);
        if state.settings.fault().is_some() {
            let forced = Co2Lockout {
                manual_lock: true,
                ..*state.lockout
            };
            state.lockout.set(forced);
        }

        Self {
            state: Mutex::new(state),
            persistence,
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn with_drained(self, drained: DrainedFeed) -> Self {
        self.lock().drained = drained;
        self
    }

    pub fn change_signal(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }

    pub fn status(&self) -> Co2StatusDto {
        self.lock().status(Instant::now())
    }

    pub fn settings(&self) -> Co2Settings {
        *self.lock().settings
    }

    pub fn apply_settings(&self, patch: Co2SettingsPatch) -> Result<Co2Settings, Co2SettingsError> {
        let candidate = {
            let mut state = self.lock();
            state.settings.patch(
                || load_valid_settings(&self.persistence),
                |current| patch.merge_onto(*current),
                |next| next.validate().map_err(Co2SettingsError::Invalid),
                |next| {
                    self.persistence
                        .store_settings(next)
                        .map_err(Co2SettingsError::NotPersisted)
                },
            )?;
            *state.settings
        };

        self.notify.notify_one();

        Ok(candidate)
    }

    pub fn observe(&self, observation: Co2Observation, now: Instant, epoch_s: Option<u64>) {
        let mut state = self.lock();
        state
            .settings
            .reread(now, || load_valid_settings(&self.persistence));
        let previous = state.observation.replace(observation);
        let floor = state.settings.ph_floor;
        let trip = Duration::from_secs(u64::from(state.settings.ph_trip_s));
        let tripped = state.trip.observe(previous, observation, floor, trip, now);

        if let Some((ph, at)) = tripped.filter(|_| state.lockout.ph_latch.is_none()) {
            let latched = Co2Lockout {
                ph_latch: Some(PhLatch {
                    tripped_at_epoch_s: epoch_s
                        .and_then(|epoch| epoch.checked_sub((now - at).as_secs())),
                    ph,
                }),
                ..*state.lockout
            };
            state.lockout.set(latched);
            state.write_pending = true;
            tracing::warn!(ph, "CO2 closed by the pH latch");
        }

        if !state.write_pending {
            return;
        }

        if let Err(reason) = self.lockout_write_back(&mut state, |lockout| *lockout) {
            tracing::error!(reason, "CO2 lockout not persisted, holding it in RAM");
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
            lockout_unsaved: state.lockout_unsaved(),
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
            if locked {
                let forced = Co2Lockout {
                    manual_lock: true,
                    ..*state.lockout
                };
                state.lockout.set(forced);
                state.write_pending = true;
            }

            let written = self.lockout_write_back(&mut state, |lockout| Co2Lockout {
                manual_lock: locked,
                ..*lockout
            });

            if let Err(reason) = written {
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
            self.lockout_read_back(&mut state)
                .map_err(Co2LatchError::NotPersisted)?;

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

            self.lockout_write_back(&mut state, |lockout| Co2Lockout {
                ph_latch: None,
                ..*lockout
            })
            .map_err(Co2LatchError::NotPersisted)?;

            state.trip.reset();
            state.status(now)
        };

        self.notify.notify_one();

        Ok(status)
    }

    fn lockout_write_back(
        &self,
        state: &mut State,
        change: impl FnOnce(&Co2Lockout) -> Co2Lockout,
    ) -> Result<(), &'static str> {
        state.lockout.write_back(
            || self.persistence.load_lockout(),
            merge_lockout,
            |next| self.persistence.store_lockout(next),
            change,
        )?;
        state.write_pending = false;

        Ok(())
    }

    fn lockout_read_back(&self, state: &mut State) -> Result<(), &'static str> {
        state
            .lockout
            .read_back(|| self.persistence.load_lockout(), merge_lockout)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("CO2 mutex poisoned")
    }
}

fn load_valid_settings(
    persistence: &impl Co2Persistence,
) -> Result<Option<Co2Settings>, RecordError> {
    persistence.load_settings().and_then(|stored| match stored {
        Some(stored) if stored.validate().is_err() => {
            Err(RecordError::Damaged("the stored CO2 settings are invalid"))
        }
        other => Ok(other),
    })
}

fn merge_lockout(current: &Co2Lockout, stored: Co2Lockout) -> Co2Lockout {
    Co2Lockout {
        manual_lock: current.manual_lock || stored.manual_lock,
        ph_latch: stored.ph_latch.or(current.ph_latch),
    }
}
