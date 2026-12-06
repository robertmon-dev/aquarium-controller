use std::time::Instant;

use super::AlarmLimits;
use crate::domain::{Alert, IncidentKey, IncidentKind, Notice, Occurrence, Vitals};

const RETURN_MARGIN_C: f32 = 0.3;
const PEAK_STEP_HUNDREDTHS: f32 = 10.0;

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
    peaks: [Option<f32>; 2],
    resumed: [bool; 2],
}

const BANDS: [(Band, IncidentKind, Notice); 2] = [
    (
        Band::High,
        IncidentKind::TemperatureHigh,
        Notice::TemperatureHigh,
    ),
    (
        Band::Low,
        IncidentKind::TemperatureLow,
        Notice::TemperatureLow,
    ),
];

impl Temperature {
    pub(super) fn resume(&mut self, kind: IncidentKind, peak: Option<f32>) {
        let Some(index) = BANDS
            .iter()
            .position(|(_, band_kind, _)| *band_kind == kind)
        else {
            return;
        };
        self.resumed[index] = true;
        self.peaks[index] = peak;
    }

    pub(super) fn observe(
        &mut self,
        vitals: &Vitals,
        now: Instant,
        limits: AlarmLimits,
    ) -> Vec<Occurrence> {
        let readings = [vitals.tank_c, vitals.sump_c];
        if readings.iter().any(Option::is_some) {
            self.apply_resumed(readings, limits);
        }
        let entered: [Option<Band>; 2] = std::array::from_fn(|index| {
            readings[index].and_then(|celsius| self.probes[index].observe(celsius, now, limits))
        });
        let mut occurrences = Vec::new();
        for (index, (band, _, notice)) in BANDS.into_iter().enumerate() {
            let announced = self.probes.iter().zip(entered).any(|(probe, entered)| {
                entered.is_none() && probe.band == band && probe.reporting(now, limits)
            });
            if !entered.contains(&Some(band)) || announced {
                continue;
            }
            let celsius = self.offending(band, readings);
            self.peaks[index] = celsius;
            occurrences.push(
                Alert {
                    notice,
                    celsius,
                    subject: None,
                    debug: false,
                }
                .into(),
            );
        }
        let all_normal = self.probes.iter().all(|probe| probe.band == Band::Normal);
        if entered.contains(&Some(Band::Normal)) && all_normal {
            occurrences.push(
                Alert {
                    notice: Notice::TemperatureNormal,
                    celsius: readings.into_iter().flatten().reduce(f32::max),
                    subject: None,
                    debug: false,
                }
                .into(),
            );
        }
        for (index, (band, kind, _)) in BANDS.into_iter().enumerate() {
            let Some(current) = self.offending(band, readings) else {
                let in_band = self.probes.iter().any(|probe| probe.band == band);
                if !in_band && !self.resumed[index] {
                    self.peaks[index] = None;
                }
                continue;
            };
            let beyond = match self.peaks[index] {
                None => true,
                Some(peak) if band == Band::Low => {
                    ((peak - current) * 100.0).round() >= PEAK_STEP_HUNDREDTHS
                }
                Some(peak) => ((current - peak) * 100.0).round() >= PEAK_STEP_HUNDREDTHS,
            };
            if beyond {
                self.peaks[index] = Some(current);
                occurrences.push(Occurrence::Peak(IncidentKey::plain(kind), current));
            }
        }
        occurrences
    }

    fn apply_resumed(&mut self, readings: [Option<f32>; 2], limits: AlarmLimits) {
        let resumed = std::mem::take(&mut self.resumed);
        let midpoint = f32::midpoint(limits.min_c, limits.max_c);
        for (probe, reading) in self.probes.iter_mut().zip(readings) {
            let Some(celsius) = reading else { continue };
            let band = match resumed {
                [true, true] if celsius < midpoint => Band::Low,
                [true, _] => Band::High,
                [false, true] => Band::Low,
                [false, false] => continue,
            };
            probe.band = band;
        }
    }

    fn offending(&self, band: Band, readings: [Option<f32>; 2]) -> Option<f32> {
        let offending = self
            .probes
            .iter()
            .zip(readings)
            .filter(|(probe, _)| probe.band == band)
            .filter_map(|(_, celsius)| celsius);
        if band == Band::Low {
            offending.reduce(f32::min)
        } else {
            offending.reduce(f32::max)
        }
    }
}
