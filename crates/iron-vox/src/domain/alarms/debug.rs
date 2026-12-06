use std::time::{Duration, Instant};

use crate::domain::{Alert, Notice, Subject};

#[derive(Clone, Default)]
pub(super) struct DebugWatch {
    since: Option<Instant>,
    carried: Duration,
    reminded: u128,
}

impl DebugWatch {
    pub(super) const fn active(&self) -> bool {
        self.since.is_some()
    }

    pub(super) fn resume(
        &mut self,
        elapsed: Duration,
        now: Instant,
        remind_every: Option<Duration>,
    ) {
        self.since = Some(now);
        self.carried = elapsed;
        self.reminded = remind_every
            .filter(|every| !every.is_zero())
            .map_or(0, |every| elapsed.as_nanos() / every.as_nanos());
    }

    pub(super) fn observe(
        &mut self,
        debug: bool,
        now: Instant,
        remind_every: Option<Duration>,
    ) -> Option<Alert> {
        match (debug, self.since) {
            (true, None) => {
                self.since = Some(now);
                Some(Alert {
                    debug: true,
                    ..Notice::DebugEntered.into()
                })
            }
            (true, Some(since)) => {
                let every = remind_every.filter(|every| !every.is_zero())?;
                let lasted = now.duration_since(since) + self.carried;
                let periods = lasted.as_nanos() / every.as_nanos();
                if periods <= self.reminded {
                    return None;
                }
                self.reminded = periods;
                Some(Alert {
                    notice: Notice::DebugReminder,
                    celsius: None,
                    subject: Subject::new(&(lasted.as_secs() / 60).to_string()),
                    debug: true,
                })
            }
            (false, Some(_)) => {
                self.since = None;
                self.carried = Duration::ZERO;
                self.reminded = 0;
                Some(Notice::DebugLeft.into())
            }
            (false, None) => None,
        }
    }
}
