use std::time::Instant;

use super::AlarmLimits;
use crate::domain::{Alert, Notice, Vitals};

const RETURN_MARGIN_C: f32 = 0.3;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Band {
    #[default]
    Normal,
    High,
    Low,
}

#[derive(Clone, Copy, Default)]
struct Probe {
    band: Band,
    crossing: Option<(Band, Instant)>,
    seen: Option<Instant>,
}

impl Probe {
    fn observe(&mut self, celsius: f32, now: Instant, limits: AlarmLimits) -> Option<Band> {
        if !self.reporting(now, limits) {
            self.crossing = None;
        }
        self.seen = Some(now);
        let target = self.target(celsius, limits);
        if target == self.band {
            self.crossing = None;
            return None;
        }
        let since = match self.crossing {
            Some((band, since)) if band == target => since,
            _ => now,
        };
        let wait = match target {
            Band::Normal => limits.recovery_after,
            Band::High | Band::Low => limits.alert_after,
        };
        if now.duration_since(since) < wait {
            self.crossing = Some((target, since));
            return None;
        }
        self.crossing = None;
        self.band = target;
        Some(target)
    }

    fn reporting(self, now: Instant, limits: AlarmLimits) -> bool {
        self.seen
            .is_some_and(|at| now.duration_since(at) <= limits.stall_after)
    }

    fn target(self, celsius: f32, limits: AlarmLimits) -> Band {
        if celsius > limits.max_c {
            Band::High
        } else if celsius < limits.min_c {
            Band::Low
        } else if celsius <= limits.max_c - RETURN_MARGIN_C
            && celsius >= limits.min_c + RETURN_MARGIN_C
        {
            Band::Normal
        } else {
            self.band
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Temperature {
    probes: [Probe; 2],
}

impl Temperature {
    pub(super) fn observe(
        &mut self,
        vitals: &Vitals,
        now: Instant,
        limits: AlarmLimits,
    ) -> Vec<Alert> {
        let readings = [vitals.tank_c, vitals.sump_c];
        let entered: [Option<Band>; 2] = std::array::from_fn(|index| {
            readings[index].and_then(|celsius| self.probes[index].observe(celsius, now, limits))
        });
        let mut alerts = Vec::new();
        for (band, notice) in [
            (Band::High, Notice::TemperatureHigh),
            (Band::Low, Notice::TemperatureLow),
        ] {
            let announced = self.probes.iter().zip(entered).any(|(probe, entered)| {
                entered.is_none() && probe.band == band && probe.reporting(now, limits)
            });
            if !entered.contains(&Some(band)) || announced {
                continue;
            }
            let offending = self
                .probes
                .iter()
                .zip(readings)
                .filter(|(probe, _)| probe.band == band)
                .filter_map(|(_, celsius)| celsius);
            let celsius = if band == Band::Low {
                offending.reduce(f32::min)
            } else {
                offending.reduce(f32::max)
            };
            alerts.push(Alert {
                notice,
                celsius,
                subject: None,
                debug: false,
            });
        }
        let all_normal = self.probes.iter().all(|probe| probe.band == Band::Normal);
        if entered.contains(&Some(Band::Normal)) && all_normal {
            alerts.push(Alert {
                notice: Notice::TemperatureNormal,
                celsius: readings.into_iter().flatten().reduce(f32::max),
                subject: None,
                debug: false,
            });
        }
        alerts
    }
}
