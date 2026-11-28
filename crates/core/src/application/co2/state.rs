use tokio::time::Instant;

use super::latch::PhTrip;
use super::Co2Observation;
use crate::domain::co2::{
    blocker, Co2Conditions, Co2Fault, Co2Lockout, Co2Mode, Co2OverrideState, Co2Reason,
    Co2Settings, Co2StatusDto, Co2Window,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct StoredOverride {
    pub(super) state: Co2OverrideState,
    pub(super) expires_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Output {
    pub(super) open: bool,
    pub(super) reason: Option<Co2Reason>,
    pub(super) fault: Option<Co2Fault>,
}

pub(super) struct State {
    pub(super) settings: Co2Settings,
    pub(super) lockout: Co2Lockout,
    pub(super) lockout_unsaved: bool,
    pub(super) forced: Option<StoredOverride>,
    pub(super) observation: Option<Co2Observation>,
    pub(super) output: Option<Output>,
    pub(super) window: Option<Co2Window>,
    pub(super) trip: PhTrip,
}

impl State {
    pub(super) fn new(settings: Co2Settings, lockout: Co2Lockout) -> Self {
        Self {
            settings,
            lockout,
            lockout_unsaved: false,
            forced: None,
            observation: None,
            output: None,
            window: None,
            trip: PhTrip::default(),
        }
    }

    pub(super) fn conditions_at(&self, now: Instant) -> Co2Conditions {
        self.observation
            .map_or(Co2Conditions::STALE, |observation| {
                observation.conditions_at(now)
            })
    }

    pub(super) fn live_override(&mut self, now: Instant) -> Option<StoredOverride> {
        if self.forced.is_some_and(|forced| now >= forced.expires_at) {
            self.forced = None;
        }

        self.forced
    }

    pub(super) fn status(&mut self, now: Instant) -> Co2StatusDto {
        let forced = self.live_override(now);
        let blocked = blocker(&self.lockout, &self.conditions_at(now));

        Co2StatusDto {
            open: self.output.is_some_and(|output| output.open),
            reason: self.output.map_or(blocked, |output| output.reason),
            mode: Co2Mode::from_override(forced.map(|forced| forced.state)),
            override_expires_in_s: forced.map(|forced| {
                forced
                    .expires_at
                    .saturating_duration_since(now)
                    .as_millis()
                    .div_ceil(1000) as u32
            }),
            manual_lock: self.lockout.manual_lock,
            ph_latch: self.lockout.ph_latch,
            window: self.window,
            fault: self.output.and_then(|output| output.fault),
        }
    }
}
