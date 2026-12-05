use std::time::{Duration, Instant};

use super::{Alert, Notice, Vitals};

mod debug;
mod faults;
mod temperature;

use debug::DebugWatch;
use faults::Faults;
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
    leak: bool,
    dry_since: Option<Instant>,
    temperature: Temperature,
    ph_latched: bool,
    faults: Faults,
    debug: DebugWatch,
}

impl Alarms {
    pub fn observe(
        mut self,
        sample: u64,
        vitals: &Vitals,
        now: Instant,
        limits: AlarmLimits,
    ) -> (Self, Vec<Alert>) {
        let mut lapsed = false;
        if let Some((last, at)) = self.sample {
            if last == sample {
                return (self, Vec::new());
            }
            lapsed = now.duration_since(at) > limits.stall_after;
            if lapsed {
                self.dry_since = None;
            }
        }
        self.sample = Some((sample, now));
        let was_debug = self.debug.active();
        let mode = self.debug.observe(vitals.debug, now, limits.remind_every);
        let mut alerts = Vec::new();
        alerts.extend(
            self.water_on_floor(vitals.leak, now, limits)
                .map(Alert::from),
        );
        alerts.extend(self.temperature.observe(vitals, now, limits));
        if vitals.ph_latched && !self.ph_latched {
            alerts.push(Notice::PhLatched.into());
        }
        self.ph_latched = vitals.ph_latched;
        if !vitals.debug {
            alerts.extend(
                self.faults
                    .observe(&vitals.faults, lapsed || was_debug, now, limits),
            );
        }
        for alert in &mut alerts {
            alert.debug = vitals.debug;
        }
        (self, mode.into_iter().chain(alerts).collect())
    }

    fn water_on_floor(&mut self, wet: bool, now: Instant, limits: AlarmLimits) -> Option<Notice> {
        if wet {
            self.dry_since = None;
            if self.leak {
                return None;
            }
            self.leak = true;
            return Some(Notice::LeakDetected);
        }
        if !self.leak {
            return None;
        }
        let since = *self.dry_since.get_or_insert(now);
        if now.duration_since(since) < limits.recovery_after {
            return None;
        }
        self.leak = false;
        self.dry_since = None;
        Some(Notice::LeakCleared)
    }
}
