use std::time::{Duration, Instant};

use super::{Alert, Fault, IncidentKey, IncidentKind, Notice, Occurrence, OpenIncident, Vitals};

mod debug;
mod faults;
mod floor;
mod temperature;

use debug::DebugWatch;
use faults::Faults;
use floor::Floor;
use temperature::Temperature;

#[derive(Clone, Copy, Debug)]
pub struct AlarmLimits {
    pub min_c: f32,
    pub max_c: f32,
    pub alert_after: Duration,
    pub recovery_after: Duration,
    pub stall_after: Duration,
    pub remind_every: Option<Duration>,
}

#[derive(Clone, Default)]
pub struct Alarms {
    sample: Option<(u64, Instant)>,
    floor: Floor,
    lockout: bool,
    temperature: Temperature,
    ph_latched: bool,
    faults: Faults,
    debug: DebugWatch,
}

impl Alarms {
    pub fn resume(&mut self, open: &[OpenIncident], now: Instant, limits: AlarmLimits) {
        for incident in open {
            let kind = incident.key.kind;
            match kind {
                IncidentKind::Leak => self.floor.resume(incident.key.subject),
                IncidentKind::FloodLockout => self.lockout = true,
                IncidentKind::TemperatureHigh | IncidentKind::TemperatureLow => {
                    self.temperature.resume(kind, incident.peak);
                }
                IncidentKind::PhLatched => self.ph_latched = true,
                IncidentKind::Debug => {
                    self.debug
                        .resume(incident.elapsed, now, limits.remind_every);
                }
                IncidentKind::TelemetryMissing | IncidentKind::ControllerRestarted => {}
                IncidentKind::HeaterProbeDivergence
                | IncidentKind::HeaterSensorFault
                | IncidentKind::HeaterOverTemperature
                | IncidentKind::HeaterOutputFault
                | IncidentKind::CirculationStarved
                | IncidentKind::ReturnHeld
                | IncidentKind::LevelSensorsSuspect
                | IncidentKind::ExpanderUnavailable
                | IncidentKind::FloatTripped
                | IncidentKind::FloatsPowerSuspect
                | IncidentKind::FloatsUnavailable
                | IncidentKind::FloatSensorMismatch
                | IncidentKind::BarrelFault
                | IncidentKind::Co2ValveFault
                | IncidentKind::StorageFault
                | IncidentKind::TemperatureProbeLost => {
                    if let Some(notice) = kind.fault_notice() {
                        self.faults.resume(Fault {
                            notice,
                            subject: incident.key.subject,
                        });
                    }
                }
            }
        }
    }

    pub fn observe(
        mut self,
        sample: u64,
        vitals: &Vitals,
        now: Instant,
        limits: AlarmLimits,
    ) -> (Self, Vec<Occurrence>) {
        let mut lapsed = false;
        if let Some((last, at)) = self.sample {
            if last == sample {
                return (self, Vec::new());
            }
            lapsed = now.duration_since(at) > limits.stall_after;
            if lapsed {
                self.floor.lapse();
            }
        }
        self.sample = Some((sample, now));
        let was_debug = self.debug.active();
        let mode = self.debug.observe(vitals.debug, now, limits.remind_every);
        let mut occurrences: Vec<Occurrence> = Vec::new();
        occurrences.extend(
            self.floor
                .observe(vitals.flood, now, limits)
                .into_iter()
                .map(Occurrence::from),
        );
        if !vitals.debug {
            if vitals.flood.latched && !self.lockout {
                occurrences.push(Alert::from(Notice::FloodLockout).into());
            }
            if !vitals.flood.latched && self.lockout {
                occurrences.push(Alert::from(Notice::FloodLockoutReleased).into());
            }
            self.lockout = vitals.flood.latched;
        }
        occurrences.extend(self.temperature.observe(vitals, now, limits));
        if vitals.ph_latched && !self.ph_latched {
            occurrences.push(Alert::from(Notice::PhLatched).into());
        }
        if !vitals.ph_latched && self.ph_latched {
            occurrences.push(Occurrence::Ended(IncidentKey::plain(
                IncidentKind::PhLatched,
            )));
        }
        self.ph_latched = vitals.ph_latched;
        if !vitals.debug {
            occurrences.extend(self.faults.observe(
                &vitals.faults,
                lapsed || was_debug,
                now,
                limits,
            ));
        }
        for occurrence in &mut occurrences {
            if let Occurrence::Raised { alert, .. } = occurrence {
                alert.debug = vitals.debug;
            }
        }
        (
            self,
            mode.map(Occurrence::from)
                .into_iter()
                .chain(occurrences)
                .collect(),
        )
    }
}
