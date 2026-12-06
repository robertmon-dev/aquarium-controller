use std::time::Instant;

use super::AlarmLimits;
use crate::domain::{Alert, Fault, IncidentKey, Notice, Occurrence};

#[derive(Clone, Copy)]
enum State {
    Pending { since: Instant },
    Told { gone_since: Option<Instant> },
}

#[derive(Clone, Copy)]
struct Tracked {
    fault: Fault,
    state: State,
}

#[derive(Clone, Default)]
pub(super) struct Faults {
    tracked: Vec<Tracked>,
}

impl Faults {
    pub(super) fn resume(&mut self, fault: Fault) {
        if self.tracked.iter().any(|tracked| tracked.fault == fault) {
            return;
        }
        let state = State::Told { gone_since: None };
        self.tracked.push(Tracked { fault, state });
    }

    pub(super) fn observe(
        &mut self,
        active: &[Fault],
        lapsed: bool,
        now: Instant,
        limits: AlarmLimits,
    ) -> Vec<Occurrence> {
        let mut ended = Vec::new();
        self.tracked.retain_mut(|tracked| {
            let present = active.contains(&tracked.fault);
            match &mut tracked.state {
                State::Pending { since } => {
                    if lapsed {
                        *since = now;
                    }
                    present
                }
                State::Told { gone_since } => {
                    if present {
                        *gone_since = None;
                        return true;
                    }
                    if lapsed {
                        *gone_since = None;
                    }
                    let since = *gone_since.get_or_insert(now);
                    let lasting = now.duration_since(since) < limits.recovery_after;
                    if !lasting {
                        ended.push(tracked.fault);
                    }
                    lasting
                }
            }
        });
        for &fault in active {
            if !self.tracked.iter().any(|tracked| tracked.fault == fault) {
                let state = State::Pending { since: now };
                self.tracked.push(Tracked { fault, state });
            }
        }
        let mut occurrences: Vec<Occurrence> = Vec::new();
        for tracked in &mut self.tracked {
            let State::Pending { since } = tracked.state else {
                continue;
            };
            let waits = tracked.fault.notice.waits_to_be_sure();
            if waits && now.duration_since(since) < limits.alert_after {
                continue;
            }
            tracked.state = State::Told { gone_since: None };
            occurrences.push(Alert::from(tracked.fault).into());
        }
        occurrences.extend(
            self.recovered_heaters(&ended)
                .into_iter()
                .map(Occurrence::from),
        );
        occurrences.extend(
            ended
                .iter()
                .filter_map(|fault| IncidentKey::of(*fault))
                .map(Occurrence::Ended),
        );
        occurrences
    }

    fn recovered_heaters(&self, ended: &[Fault]) -> Vec<Alert> {
        let mut recovered: Vec<Alert> = Vec::new();
        for fault in ended.iter().filter(|fault| fault.notice.is_heater_fault()) {
            let still_broken = self.tracked.iter().any(|tracked| {
                matches!(tracked.state, State::Told { .. })
                    && tracked.fault.notice.is_heater_fault()
                    && concern_the_same_heater(tracked.fault, *fault)
            });
            let alert = Alert::from(Fault {
                notice: Notice::HeaterRecovered,
                subject: fault.subject,
            });
            if !still_broken && !recovered.contains(&alert) {
                recovered.push(alert);
            }
        }
        recovered
    }
}

fn concern_the_same_heater(one: Fault, other: Fault) -> bool {
    one.subject.is_none() || other.subject.is_none() || one.subject == other.subject
}
