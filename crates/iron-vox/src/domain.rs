use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Telemetry {
    Fresh { uptime_s: u64 },
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    TelemetryMissing,
    TelemetryRestored,
}

impl Notice {
    pub fn message(self) -> &'static str {
        match self {
            Self::TelemetryMissing => "No recent aquarium telemetry.",
            Self::TelemetryRestored => "Aquarium telemetry is arriving again.",
        }
    }
}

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
    pub fn observe(
        mut self,
        reading: Option<Telemetry>,
        now: Instant,
        limits: Thresholds,
    ) -> (Self, Option<Notice>) {
        let notice = match reading {
            Some(Telemetry::Fresh { uptime_s }) => {
                self.failing_since = None;
                self.recover(uptime_s, now, limits)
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

#[cfg(test)]
mod tests;
