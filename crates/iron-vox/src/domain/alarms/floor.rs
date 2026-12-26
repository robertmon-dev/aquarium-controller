use std::time::Instant;

use super::AlarmLimits;
use crate::domain::{Alert, Flood, Notice, Subject};

const UNDER_RESERVOIR: &str = "under_reservoir";
const UNDER_SUMP: &str = "under_sump";

#[derive(Clone, Copy, Default)]
struct Zone {
    wet: bool,
    dry_since: Option<Instant>,
}

impl Zone {
    fn observe(&mut self, wet: bool, now: Instant, limits: AlarmLimits) -> Option<Notice> {
        if wet {
            self.dry_since = None;
            if self.wet {
                return None;
            }
            self.wet = true;
            return Some(Notice::LeakDetected);
        }
        if !self.wet {
            return None;
        }
        let since = *self.dry_since.get_or_insert(now);
        if now.duration_since(since) < limits.recovery_after {
            return None;
        }
        self.wet = false;
        self.dry_since = None;
        Some(Notice::LeakCleared)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Floor {
    under_reservoir: Zone,
    under_sump: Zone,
    unlocated: Zone,
}

impl Floor {
    pub(super) fn resume(&mut self, subject: Option<Subject>) {
        let zone = match subject.as_ref().map(Subject::as_str) {
            Some(UNDER_RESERVOIR) => &mut self.under_reservoir,
            Some(UNDER_SUMP) => &mut self.under_sump,
            _ => &mut self.unlocated,
        };
        zone.wet = true;
    }

    pub(super) fn lapse(&mut self) {
        for zone in [
            &mut self.under_reservoir,
            &mut self.under_sump,
            &mut self.unlocated,
        ] {
            zone.dry_since = None;
        }
    }

    pub(super) fn observe(
        &mut self,
        flood: Flood,
        now: Instant,
        limits: AlarmLimits,
    ) -> Vec<Alert> {
        [
            (
                &mut self.under_reservoir,
                flood.under_reservoir,
                Subject::new(UNDER_RESERVOIR),
            ),
            (
                &mut self.under_sump,
                flood.under_sump,
                Subject::new(UNDER_SUMP),
            ),
            (&mut self.unlocated, flood.unlocated, None),
        ]
        .into_iter()
        .filter_map(|(zone, wet, subject)| {
            zone.observe(wet, now, limits).map(|notice| Alert {
                subject,
                ..notice.into()
            })
        })
        .collect()
    }
}
