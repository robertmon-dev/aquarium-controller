mod divergence;

pub use divergence::Divergence;
use divergence::DivergenceWatch;

use super::drained::DrainedFeed;
use super::floats::FloatFeed;
use super::sleep_until_some;
use super::stored_record::StoredRecord;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::{watch, Notify};
use tokio::time::{Instant, MissedTickBehavior};

use crate::application::supervision::Heartbeat;
use crate::domain::floats::{FloatConditions, SumpMinHold};
use crate::domain::heater::{
    decide, validate_override, Decision, HeaterFault, HeaterId, HeaterMode, HeaterSettings,
    HeaterSettingsPatch, HeaterStatus, HeatersStatus, OverrideState,
};
use crate::domain::metrics::TankTelemetryDto;
use crate::domain::storage::StorageFault;
use crate::ports::inbound::{HeaterControl, HeaterSettingsError};
use crate::ports::outbound::StorageFaultSource;
use crate::ports::outbound::{
    HeaterOutputs, HeaterPersistence, HeaterStatusSource, RecordError, TemperatureSample,
};
use crate::protocol::settings_record::HEATER_RECORD_KEY;

#[derive(Debug, Clone, Copy)]
struct StoredOverride {
    state: OverrideState,
    expires_at: Option<Instant>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Output {
    on: bool,
    fault: Option<HeaterFault>,
}

struct State {
    settings: StoredRecord<HeaterSettings>,
    overrides: [Option<StoredOverride>; 2],
    outputs: [Option<Output>; 2],
}

impl State {
    fn live_override(&mut self, id: HeaterId, now: Instant) -> Option<StoredOverride> {
        let slot = &mut self.overrides[id.index()];

        if slot.is_some_and(|over| over.expires_at.is_some_and(|at| now >= at)) {
            *slot = None;
        }

        *slot
    }

    fn status(&mut self, id: HeaterId, now: Instant) -> HeaterStatus {
        let over = self.live_override(id, now);
        let output = self.outputs[id.index()];

        HeaterStatus {
            active: output.is_some_and(|output| output.on),
            mode: HeaterMode::from_override(over.map(|over| over.state)),
            fault: match output {
                Some(output) => output.fault,
                None => Some(HeaterFault::Unavailable),
            },
            override_expires_in_s: over
                .and_then(|over| over.expires_at)
                .map(|at| at.saturating_duration_since(now).as_millis().div_ceil(1000) as u32),
            target_celsius: self.settings.zone(id).target_celsius,
        }
    }

    fn all(&mut self, now: Instant) -> HeatersStatus {
        HeatersStatus {
            tank: self.status(HeaterId::Tank, now),
            sump: self.status(HeaterId::Sump, now),
        }
    }
}

pub struct HeaterService<P> {
    state: Mutex<State>,
    persistence: P,
    notify: Arc<Notify>,
}

impl<P: HeaterPersistence> HeaterService<P> {
    pub fn new(defaults: HeaterSettings, persistence: P) -> Self {
        let settings = StoredRecord::restore(load_valid(&persistence), defaults, defaults);
        if let Some(fault) = settings.fault() {
            tracing::error!(
                ?fault,
                "heater settings not loaded, regulating on the defaults"
            );
        }

        Self {
            state: Mutex::new(State {
                settings,
                overrides: [None; 2],
                outputs: [None; 2],
            }),
            persistence,
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn change_signal(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }

    pub fn active_override(&self, id: HeaterId) -> Option<OverrideState> {
        self.lock()
            .live_override(id, Instant::now())
            .map(|over| over.state)
    }

    pub fn next_override_expiry(&self) -> Option<Instant> {
        let now = Instant::now();
        let mut state = self.lock();

        HeaterId::ALL
            .into_iter()
            .filter_map(|id| state.live_override(id, now)?.expires_at)
            .min()
    }

    pub fn is_on(&self, id: HeaterId) -> bool {
        self.lock().outputs[id.index()].is_some_and(|output| output.on)
    }

    pub fn storage_faults(&self) -> Vec<StorageFault> {
        self.lock()
            .settings
            .fault()
            .map(|fault| StorageFault {
                record: HEATER_RECORD_KEY,
                fault,
            })
            .into_iter()
            .collect()
    }

    pub fn record(&self, id: HeaterId, on: bool, fault: Option<HeaterFault>) -> bool {
        let mut state = self.lock();
        let next = Output { on, fault };
        let previous = state.outputs[id.index()].replace(next);

        previous != Some(next)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("heater mutex poisoned")
    }
}

fn load_valid(persistence: &impl HeaterPersistence) -> Result<Option<HeaterSettings>, RecordError> {
    persistence.load().and_then(|stored| match stored {
        Some(stored) if stored.validate().is_err() => Err(RecordError::Damaged(
            "the stored heater settings are invalid",
        )),
        other => Ok(other),
    })
}

impl<P: HeaterPersistence> StorageFaultSource for HeaterService<P> {
    fn storage_faults(&self) -> Vec<StorageFault> {
        Self::storage_faults(self)
    }
}

impl<P: HeaterPersistence> HeaterControl for HeaterService<P> {
    fn status(&self) -> HeatersStatus {
        self.lock().all(Instant::now())
    }

    fn settings(&self) -> HeaterSettings {
        let mut state = self.lock();
        state
            .settings
            .reread(Instant::now(), || load_valid(&self.persistence));
        *state.settings
    }

    fn apply_settings(
        &self,
        patch: HeaterSettingsPatch,
    ) -> Result<HeaterSettings, HeaterSettingsError> {
        let candidate = {
            let mut state = self.lock();
            state.settings.patch(
                || load_valid(&self.persistence),
                |current| patch.merge_onto(*current),
                |next| next.validate().map_err(HeaterSettingsError::Invalid),
                |next| {
                    self.persistence
                        .store(next)
                        .map_err(HeaterSettingsError::NotPersisted)
                },
            )?;
            *state.settings
        };

        self.notify.notify_one();

        Ok(candidate)
    }

    fn set_override(
        &self,
        id: HeaterId,
        state: OverrideState,
        duration_s: Option<u32>,
    ) -> Result<HeaterStatus, &'static str> {
        validate_override(state, duration_s)?;

        let now = Instant::now();
        let status = {
            let mut guard = self.lock();
            guard.overrides[id.index()] = Some(StoredOverride {
                state,
                expires_at: duration_s.map(|seconds| now + Duration::from_secs(seconds.into())),
            });
            guard.status(id, now)
        };

        self.notify.notify_one();

        Ok(status)
    }

    fn clear_override(&self, id: HeaterId) {
        self.lock().overrides[id.index()] = None;
        self.notify.notify_one();
    }
}

impl<P: HeaterPersistence> HeaterStatusSource for HeaterService<P> {
    fn heater_status(&self) -> HeatersStatus {
        self.status()
    }
}

impl<P: HeaterPersistence> HeaterControl for Arc<HeaterService<P>> {
    fn status(&self) -> HeatersStatus {
        self.as_ref().status()
    }

    fn settings(&self) -> HeaterSettings {
        self.as_ref().settings()
    }

    fn apply_settings(
        &self,
        patch: HeaterSettingsPatch,
    ) -> Result<HeaterSettings, HeaterSettingsError> {
        self.as_ref().apply_settings(patch)
    }

    fn set_override(
        &self,
        id: HeaterId,
        state: OverrideState,
        duration_s: Option<u32>,
    ) -> Result<HeaterStatus, &'static str> {
        self.as_ref().set_override(id, state, duration_s)
    }

    fn clear_override(&self, id: HeaterId) {
        self.as_ref().clear_override(id);
    }
}

impl<P: HeaterPersistence> HeaterStatusSource for Arc<HeaterService<P>> {
    fn heater_status(&self) -> HeatersStatus {
        self.as_ref().status()
    }
}

pub struct HeaterController<O, P> {
    outputs: O,
    service: Arc<HeaterService<P>>,
    levels: [bool; 2],
    uncertain: [bool; 2],
    cross_cutoff: [bool; 2],
    divergence: DivergenceWatch,
    floats: FloatFeed,
    drained: DrainedFeed,
    float_hold: SumpMinHold,
    floats_checked: Option<Instant>,
}

impl<O: HeaterOutputs, P: HeaterPersistence> HeaterController<O, P> {
    pub fn new(outputs: O, service: Arc<HeaterService<P>>) -> Self {
        Self {
            outputs,
            service,
            levels: [false; 2],
            uncertain: [false; 2],
            cross_cutoff: [false; 2],
            divergence: DivergenceWatch::default(),
            floats: FloatFeed::default(),
            drained: DrainedFeed::default(),
            float_hold: SumpMinHold::default(),
            floats_checked: None,
        }
    }

    pub fn with_floats(mut self, floats: FloatFeed) -> Self {
        self.floats = floats;
        self
    }

    pub fn with_drained(mut self, drained: DrainedFeed) -> Self {
        self.drained = drained;
        self
    }

    pub fn tick(&mut self, sample: Option<&TemperatureSample>) -> bool {
        let now = Instant::now();
        let elapsed = self
            .floats_checked
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        self.floats_checked = Some(now);
        let low_water = self
            .float_hold
            .apply(FloatConditions::from_input(self.floats.input(now)), elapsed)
            .sump_min;
        let drained = self.drained.get();
        let settings = self.service.settings();
        let mut changed = false;

        for id in HeaterId::ALL {
            let own = sample.and_then(|sample| reading(sample, id));
            let other = sample.and_then(|sample| reading(sample, id.other()));
            let decision = if drained {
                Decision {
                    on: false,
                    fault: Some(HeaterFault::SystemDrained),
                }
            } else if low_water && id == HeaterId::Sump {
                Decision {
                    on: false,
                    fault: Some(HeaterFault::LowWater),
                }
            } else if self.divergence.tripped() {
                Decision {
                    on: false,
                    fault: Some(HeaterFault::ProbeDivergence),
                }
            } else {
                decide(
                    own,
                    settings.zone(id),
                    settings.cutoff_celsius,
                    self.service.active_override(id),
                    self.service.is_on(id),
                    other,
                )
            };

            let cross_cutoff = decision.fault == Some(HeaterFault::OverTemperature)
                && own.is_some_and(|value| value < settings.cutoff_celsius);
            let previous = &mut self.cross_cutoff[id.index()];
            if cross_cutoff && !*previous {
                tracing::warn!(
                    heater = id.name(),
                    probe_zone = id.other().name(),
                    temperature_celsius = ?other,
                    cutoff_celsius = settings.cutoff_celsius,
                    "heater cutoff triggered by the other zone"
                );
            }
            *previous = cross_cutoff;

            let output = self.drive(id, decision);
            changed |= self.service.record(id, output.on, output.fault);
        }

        changed
    }

    fn retrying(&self) -> bool {
        self.uncertain.contains(&true)
    }

    fn drive(&mut self, id: HeaterId, decision: Decision) -> Output {
        let index = id.index();

        if self.uncertain[index] {
            if let Err(reason) = self.write(id, false) {
                tracing::error!(heater = id.name(), reason, "heater output still not off");
                return self.output_error(id);
            }

            self.uncertain[index] = false;
        }

        match self.write(id, decision.on) {
            Ok(()) => Output {
                on: decision.on,
                fault: decision.fault,
            },
            Err(reason) => {
                tracing::error!(heater = id.name(), reason, "heater output failed");

                let off = if decision.on {
                    self.write(id, false)
                } else {
                    Err(reason)
                };

                if let Err(reason) = off {
                    tracing::error!(
                        heater = id.name(),
                        reason,
                        "heater output could not be forced off"
                    );
                    self.uncertain[index] = true;
                }

                self.output_error(id)
            }
        }
    }

    fn write(&mut self, id: HeaterId, on: bool) -> Result<(), &'static str> {
        self.outputs.set(id, on)?;
        self.levels[id.index()] = on;
        Ok(())
    }

    fn output_error(&self, id: HeaterId) -> Output {
        Output {
            on: self.levels[id.index()],
            fault: Some(HeaterFault::OutputError),
        }
    }
}

fn reading(sample: &TemperatureSample, id: HeaterId) -> Option<f32> {
    match id {
        HeaterId::Tank => sample.tank_celsius,
        HeaterId::Sump => sample.sump_celsius,
    }
}

pub async fn probe_heaters(outputs: &mut impl HeaterOutputs, period: Duration) -> ! {
    let mut ticker = tokio::time::interval(period);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        for id in HeaterId::ALL {
            ticker.tick().await;
            match outputs.set(id, true) {
                Ok(()) => tracing::info!(heater = id.name(), on = true, "SSR probe"),
                Err(reason) => tracing::error!(heater = id.name(), reason, "SSR probe ON failed"),
            }
            loop {
                ticker.tick().await;
                match outputs.set(id, false) {
                    Ok(()) => {
                        tracing::info!(heater = id.name(), on = false, "SSR probe");
                        break;
                    }
                    Err(reason) => {
                        tracing::error!(heater = id.name(), reason, "SSR probe retrying OFF")
                    }
                }
            }
        }
    }
}

pub const OUTPUT_RETRY: Duration = Duration::from_secs(1);

pub struct HeaterInputs {
    pub temperatures: watch::Receiver<Option<TemperatureSample>>,
    pub snapshots: watch::Receiver<TankTelemetryDto>,
}

pub async fn heater_loop<O, P>(
    mut controller: HeaterController<O, P>,
    mut inputs: HeaterInputs,
    divergence: Divergence,
    api_changed: Arc<Notify>,
    republish: Arc<Notify>,
    watchdog: Duration,
    heartbeat: Heartbeat,
) where
    O: HeaterOutputs,
    P: HeaterPersistence,
{
    let mut confirmed_until = None;
    let mut snapshots_open = true;
    let mut stale_at = Some(Instant::now() + watchdog);
    let mut ticker = tokio::time::interval(OUTPUT_RETRY);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        heartbeat.beat();

        let announce_at = [stale_at, controller.service.next_override_expiry()]
            .into_iter()
            .flatten()
            .min();

        let wake_at = [
            announce_at,
            confirmed_until,
            controller.divergence.deadline(),
        ]
        .into_iter()
        .flatten()
        .min();
        let previous_confirmation = confirmed_until;
        let announce = tokio::select! {
            biased;
            received = inputs.snapshots.changed(), if snapshots_open => {
                snapshots_open = received.is_ok();
                confirmed_until = (snapshots_open && inputs.snapshots.borrow_and_update().pumps.return_confirmed)
                    .then(|| Instant::now() + watchdog);
                false
            }
            received = inputs.temperatures.changed() => {
                if received.is_err() {
                    controller.tick(None);
                    return;
                }
                false
            }
            () = api_changed.notified() => true,
            () = sleep_until_some(wake_at) => false,
            _ = ticker.tick() => {
                if !controller.retrying() && !controller.floats.fitted() {
                    continue;
                }
                false
            }
        };

        let now = Instant::now();
        if previous_confirmation.is_some_and(|at| now >= at) {
            controller.divergence.interrupt();
        }
        confirmed_until = confirmed_until.filter(|at| now < *at);
        let latest = *inputs.temperatures.borrow_and_update();
        let fresh = latest.filter(|sample| now < sample.measured_at + watchdog);
        stale_at = fresh.map(|sample| sample.measured_at + watchdog);

        controller
            .divergence
            .update(divergence, fresh.as_ref(), confirmed_until.is_some(), now);
        if controller.tick(fresh.as_ref()) || announce || announce_at.is_some_and(|at| now >= at) {
            republish.notify_one();
        }
    }
}

#[cfg(test)]
mod tests;
