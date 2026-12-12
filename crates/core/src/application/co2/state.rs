use tokio::time::Instant;

use super::latch::PhTrip;
use super::Co2Observation;
use crate::application::drained::DrainedFeed;
use crate::application::stored_record::StoredRecord;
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
pub(super) struct Report {
    pub(super) open: bool,
    pub(super) reason: Option<Co2Reason>,
    pub(super) fault: Option<Co2Fault>,
    pub(super) window: Option<Co2Window>,
    pub(super) mode: Co2Mode,
    pub(super) ph_latched: bool,
    pub(super) lockout_unsaved: bool,
}

pub(super) struct State {
    pub(super) settings: StoredRecord<Co2Settings>,
    pub(super) lockout: StoredRecord<Co2Lockout>,
    pub(super) write_pending: bool,
    pub(super) forced: Option<StoredOverride>,
    pub(super) observation: Option<Co2Observation>,
    pub(super) report: Option<Report>,
    pub(super) trip: PhTrip,
    pub(super) drained: DrainedFeed,
}

impl State {
    pub(super) fn new(
        settings: StoredRecord<Co2Settings>,
        lockout: StoredRecord<Co2Lockout>,
    ) -> Self {
        Self {
            settings,
            lockout,
            write_pending: false,
            forced: None,
            observation: None,
            report: None,
            trip: PhTrip::default(),
            drained: DrainedFeed::default(),
        }
    }

    pub(super) fn conditions_at(&self, now: Instant) -> Co2Conditions {
        let conditions = self
            .observation
            .map_or(Co2Conditions::STALE, |observation| {
                observation.conditions_at(now)
            });

        Co2Conditions {
            system_drained: self.drained.get(),
            ..conditions
        }
    }

    pub(super) fn lockout_unsaved(&self) -> bool {
        self.lockout.unsaved()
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
            open: self.report.is_some_and(|report| report.open),
            reason: self.report.map_or(blocked, |report| report.reason),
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
            lockout_unsaved: self.lockout_unsaved(),
            window: self.report.and_then(|report| report.window),
            fault: self.report.and_then(|report| report.fault),
        }
    }
}
