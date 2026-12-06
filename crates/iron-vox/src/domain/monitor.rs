use std::time::{Duration, Instant};

use super::{Notice, Telemetry};

#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    pub outage_after: Duration,
    pub recovery_after: Duration,
    pub stall_after: Duration,
}

#[derive(Clone, Copy, Default)]
pub struct Monitor {
    missing: bool,
    failing_since: Option<Instant>,
    sample: Option<(u64, Instant)>,
    recovery: Option<Recovery>,
}

#[derive(Clone, Copy)]
struct Recovery {
    since: Instant,
    advanced_at: Instant,
    sample: u64,
}

impl Recovery {
    fn begin(sample: u64, now: Instant) -> Self {
        Self {
            since: now,
            advanced_at: now,
            sample,
        }
    }

    fn follow(self, sample: u64, now: Instant, stall_after: Duration) -> Self {
        if sample == self.sample {
            self
        } else if now.duration_since(self.advanced_at) > stall_after {
            Self::begin(sample, now)
        } else {
            Self {
                advanced_at: now,
                sample,
                ..self
            }
        }
    }

    fn lasted(self) -> Duration {
        self.advanced_at.duration_since(self.since)
    }
}

impl Monitor {
    pub fn resume(&mut self) {
        self.missing = true;
    }

    pub fn observe(
        mut self,
        reading: Option<Telemetry>,
        now: Instant,
        limits: Thresholds,
    ) -> (Self, Option<Notice>) {
        let notice = match reading {
            Some(Telemetry::Fresh { uptime_s }) => {
                self.failing_since = None;
                if self.frozen(uptime_s, now, limits) {
                    self.recovery = None;
                    self.lose()
                } else {
                    self.recover(uptime_s, now, limits)
                }
            }
            Some(Telemetry::Missing) => {
                self.failing_since = None;
                self.recovery = None;
                self.lose()
            }
            None => {
                self.recovery = None;
                let since = *self.failing_since.get_or_insert(now);
                if now.duration_since(since) >= limits.outage_after {
                    self.lose()
                } else {
                    None
                }
            }
        };
        (self, notice)
    }

    fn frozen(&mut self, sample: u64, now: Instant, limits: Thresholds) -> bool {
        match self.sample {
            Some((last, since)) if last == sample => {
                now.duration_since(since) >= limits.outage_after
            }
            _ => {
                self.sample = Some((sample, now));
                false
            }
        }
    }

    fn lose(&mut self) -> Option<Notice> {
        if self.missing {
            return None;
        }
        self.missing = true;
        Some(Notice::TelemetryMissing)
    }

    fn recover(&mut self, sample: u64, now: Instant, limits: Thresholds) -> Option<Notice> {
        if !self.missing {
            return None;
        }
        let recovery = match self.recovery {
            Some(recovery) => recovery.follow(sample, now, limits.stall_after),
            None => Recovery::begin(sample, now),
        };
        if recovery.lasted() < limits.recovery_after {
            self.recovery = Some(recovery);
            return None;
        }
        self.recovery = None;
        self.missing = false;
        Some(Notice::TelemetryRestored)
    }
}
