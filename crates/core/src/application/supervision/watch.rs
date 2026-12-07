use std::time::{Duration, Instant};

use crate::domain::supervision::{LoopHealthDto, LoopName};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Feed,
    Stall(LoopName),
    Recovered(LoopName),
}

struct Tracked {
    name: LoopName,
    budget: Duration,
    last_beat: Instant,
    max_silent: Duration,
    beaten: bool,
}

impl Tracked {
    fn silent(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.last_beat)
    }
}

pub struct HeartbeatWatch {
    budgets: Vec<(LoopName, Duration)>,
    tracked: Vec<Tracked>,
    beats_since_check: usize,
    stalled: Option<LoopName>,
}

impl HeartbeatWatch {
    pub fn new(budgets: Vec<(LoopName, Duration)>) -> Self {
        let mut unique: Vec<(LoopName, Duration)> = Vec::with_capacity(budgets.len());
        for (name, budget) in budgets {
            if name != LoopName::Main && unique.iter().all(|(known, _)| *known != name) {
                unique.push((name, budget));
            }
        }
        Self {
            budgets: unique,
            tracked: Vec::new(),
            beats_since_check: 0,
            stalled: None,
        }
    }

    pub fn register(&mut self, name: LoopName, now: Instant, grace: Duration) {
        if self.tracked.iter().any(|tracked| tracked.name == name) {
            return;
        }
        let Some(&(_, budget)) = self.budgets.iter().find(|(known, _)| *known == name) else {
            return;
        };
        self.tracked.push(Tracked {
            name,
            budget,
            last_beat: now + grace,
            max_silent: Duration::ZERO,
            beaten: false,
        });
    }

    pub fn ready(&self) -> bool {
        !self.tracked.is_empty() && self.tracked.iter().all(|tracked| tracked.beaten)
    }

    pub fn beat(&mut self, name: LoopName, now: Instant) {
        if let Some(tracked) = self.tracked.iter_mut().find(|tracked| tracked.name == name) {
            tracked.max_silent = tracked.max_silent.max(tracked.silent(now));
            tracked.last_beat = now;
            tracked.beaten = true;
            self.beats_since_check += 1;
            return;
        }
        let Some(&(_, budget)) = self.budgets.iter().find(|(known, _)| *known == name) else {
            return;
        };
        self.beats_since_check += 1;
        self.tracked.push(Tracked {
            name,
            budget,
            last_beat: now,
            max_silent: Duration::ZERO,
            beaten: true,
        });
    }

    pub fn check(&mut self, now: Instant) -> Verdict {
        let silent_everywhere = self.tracked.len() >= 2 && self.beats_since_check == 0;
        self.beats_since_check = 0;
        let overdue = self
            .in_budget_order()
            .find(|tracked| tracked.silent(now) > tracked.budget)
            .map(|tracked| tracked.name);
        match (overdue, self.stalled) {
            (Some(_), Some(stalled)) => Verdict::Stall(stalled),
            (Some(name), None) => {
                let name = if silent_everywhere {
                    LoopName::Main
                } else {
                    name
                };
                self.stalled = Some(name);
                Verdict::Stall(name)
            }
            (None, Some(stalled)) => {
                self.stalled = None;
                Verdict::Recovered(stalled)
            }
            (None, None) => Verdict::Feed,
        }
    }

    pub fn loops(&self, now: Instant) -> Vec<LoopHealthDto> {
        self.in_budget_order()
            .map(|tracked| {
                let silent = tracked.silent(now);
                LoopHealthDto {
                    name: tracked.name,
                    silent_ms: millis(silent),
                    max_silent_ms: millis(tracked.max_silent.max(silent)),
                    budget_ms: millis(tracked.budget),
                }
            })
            .collect()
    }

    fn in_budget_order(&self) -> impl Iterator<Item = &Tracked> {
        self.budgets
            .iter()
            .filter_map(|(name, _)| self.tracked.iter().find(|tracked| tracked.name == *name))
    }
}

fn millis(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
