use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Space,
    PostgresDump,
    InfluxDump,
    Repository,
    Retention,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Space => "space",
            Self::PostgresDump => "postgres_dump",
            Self::InfluxDump => "influx_dump",
            Self::Repository => "repository",
            Self::Retention => "retention",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retention {
    pub daily: u32,
    pub weekly: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct History {
    pub last_success: Option<SystemTime>,
    pub last_attempt: Option<SystemTime>,
    failed: Option<Stage>,
    unreadable: bool,
}

impl History {
    pub fn succeeded(self, at: SystemTime) -> Self {
        Self {
            last_success: Some(at),
            last_attempt: Some(at),
            failed: None,
            unreadable: false,
        }
    }

    pub fn failed(self, stage: Stage, at: SystemTime) -> Self {
        Self {
            last_attempt: Some(at),
            failed: Some(stage),
            ..self
        }
    }

    pub fn unreadable(self) -> Self {
        Self {
            unreadable: true,
            ..self
        }
    }

    pub fn listed(self, newest: Option<SystemTime>) -> Self {
        let recovered = newest
            .zip(self.last_attempt)
            .is_some_and(|(newest, attempt)| newest > attempt);
        Self {
            last_success: newest,
            failed: if recovered { None } else { self.failed },
            unreadable: false,
            ..self
        }
    }

    pub fn failure(self) -> Option<Stage> {
        if self.unreadable {
            Some(Stage::Repository)
        } else {
            self.failed
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Schedule {
    pub every: Duration,
    pub retry: Duration,
}

impl Schedule {
    pub fn wait(self, history: &History, now: SystemTime) -> Duration {
        let due = match (history.failed, history.last_attempt, history.last_success) {
            (Some(_), Some(attempt), _) => attempt + self.retry,
            (_, _, Some(success)) => success + self.every,
            _ => now,
        };
        due.duration_since(now).unwrap_or_default().min(self.every)
    }
}

#[cfg(test)]
mod tests;
