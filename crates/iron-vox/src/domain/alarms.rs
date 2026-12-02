use std::time::{Duration, Instant};

use super::{Alert, Notice, Vitals};

const RETURN_MARGIN_C: f32 = 0.3;

#[derive(Clone, Copy, Debug)]
pub struct AlarmLimits {
    pub min_c: f32,
    pub max_c: f32,
    pub alert_after: Duration,
    pub recovery_after: Duration,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Band {
    #[default]
    Normal,
    High,
    Low,
}

#[derive(Clone, Copy, Default)]
struct Probes {
    tank: bool,
    sump: bool,
}

impl Probes {
    fn of(vitals: Vitals) -> Self {
        Self {
            tank: vitals.tank_c.is_some(),
            sump: vitals.sump_c.is_some(),
        }
    }

    fn covers(self, other: Self) -> bool {
        (self.tank || !other.tank) && (self.sump || !other.sump)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Alarms {
    leak: bool,
    dry_since: Option<Instant>,
    band: Band,
    alerted_with: Probes,
    crossing: Option<(Band, Instant)>,
    ph_latched: bool,
}

impl Alarms {
    pub fn observe(
        mut self,
        vitals: Vitals,
        now: Instant,
        limits: AlarmLimits,
    ) -> (Self, Vec<Alert>) {
        let mut alerts = Vec::new();
        alerts.extend(
            self.water_on_floor(vitals.leak, now, limits)
                .map(Alert::from),
        );
        alerts.extend(self.temperature(vitals, now, limits));
        if vitals.ph_latched && !self.ph_latched {
            alerts.push(Notice::PhLatched.into());
        }
        self.ph_latched = vitals.ph_latched;
        (self, alerts)
    }

    pub fn interrupted(mut self) -> Self {
        self.dry_since = None;
        self.crossing = None;
        self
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

    fn temperature(&mut self, vitals: Vitals, now: Instant, limits: AlarmLimits) -> Option<Alert> {
        let readings = [vitals.tank_c, vitals.sump_c];
        let warmest = readings.into_iter().flatten().reduce(f32::max);
        let coldest = readings.into_iter().flatten().reduce(f32::min);
        let (Some(warmest), Some(coldest)) = (warmest, coldest) else {
            self.crossing = None;
            return None;
        };
        let target = if warmest > limits.max_c {
            Band::High
        } else if coldest < limits.min_c {
            Band::Low
        } else if warmest <= limits.max_c - RETURN_MARGIN_C
            && coldest >= limits.min_c + RETURN_MARGIN_C
            && Probes::of(vitals).covers(self.alerted_with)
        {
            Band::Normal
        } else {
            self.band
        };
        if target == self.band {
            self.crossing = None;
            return None;
        }
        let since = match self.crossing {
            Some((band, since)) if band == target => since,
            _ => now,
        };
        let (notice, celsius, wait) = match target {
            Band::High => (Notice::TemperatureHigh, warmest, limits.alert_after),
            Band::Low => (Notice::TemperatureLow, coldest, limits.alert_after),
            Band::Normal => (Notice::TemperatureNormal, warmest, limits.recovery_after),
        };
        if now.duration_since(since) < wait {
            self.crossing = Some((target, since));
            return None;
        }
        self.crossing = None;
        self.band = target;
        self.alerted_with = match target {
            Band::Normal => Probes::default(),
            _ => Probes::of(vitals),
        };
        Some(Alert {
            notice,
            celsius: Some(celsius),
        })
    }
}
