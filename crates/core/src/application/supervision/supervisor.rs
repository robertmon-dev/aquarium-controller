use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tracing::{error, warn};

use super::watch::{HeartbeatWatch, Verdict};
use crate::domain::pump::Supervision;
use crate::domain::supervision::{LoopName, WatchdogDto, WatchdogState};
use crate::ports::outbound::{StallRecord, Supervised, WatchdogFeed};

pub type WatchdogSlot = Arc<Mutex<WatchdogDto>>;

pub struct Supervisor<F, R> {
    watch: HeartbeatWatch,
    feed: Option<F>,
    record: R,
    supervised: Vec<Arc<dyn Supervised + Send + Sync>>,
    slot: WatchdogSlot,
    saved: Option<LoopName>,
}

impl<F: WatchdogFeed, R: StallRecord> Supervisor<F, R> {
    pub fn new(
        watch: HeartbeatWatch,
        feed: Option<F>,
        record: R,
        supervised: Vec<Arc<dyn Supervised + Send + Sync>>,
        slot: WatchdogSlot,
    ) -> Self {
        let supervisor = Self {
            watch,
            feed,
            record,
            supervised,
            slot,
            saved: None,
        };
        supervisor.supervise(Supervision::Unavailable);
        supervisor
    }

    pub fn register(&mut self, name: LoopName, now: Instant, grace: Duration) {
        self.watch.register(name, now, grace);
    }

    pub fn beat(&mut self, name: LoopName, now: Instant) {
        self.watch.beat(name, now);
    }

    pub fn check(&mut self, now: Instant) {
        let state = match self.watch.check(now) {
            Verdict::Stall(name) => {
                if self.saved != Some(name) {
                    self.record.save(name);
                    self.saved = Some(name);
                    if name == LoopName::Main {
                        error!(
                            "The main task stopped running its loops, the watchdog is no longer fed"
                        );
                    } else {
                        error!(
                            loop_name = name.as_str(),
                            "A control loop stopped beating, the watchdog is no longer fed"
                        );
                    }
                }
                self.supervise(Supervision::Unavailable);
                WatchdogState::Stalled
            }
            Verdict::Recovered(name) => {
                warn!(
                    loop_name = name.as_str(),
                    "The stalled loop is beating again"
                );
                self.record.clear();
                self.saved = None;
                self.feed()
            }
            Verdict::Feed => self.feed(),
        };
        let snapshot = WatchdogDto {
            state,
            loops: self.watch.loops(now),
        };
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = snapshot;
    }

    fn feed(&mut self) -> WatchdogState {
        let fed = self.feed.as_mut().map(WatchdogFeed::feed);
        match fed {
            Some(Ok(())) => {
                let ready = self.watch.ready();
                self.supervise(if ready {
                    Supervision::Active
                } else {
                    Supervision::Unavailable
                });
                WatchdogState::Armed
            }
            Some(Err(reason)) => {
                error!(%reason, "Watchdog feed failed");
                self.supervise(Supervision::Unavailable);
                WatchdogState::Unavailable
            }
            None => {
                self.supervise(Supervision::Unavailable);
                WatchdogState::Unavailable
            }
        }
    }

    fn supervise(&self, supervision: Supervision) {
        for service in &self.supervised {
            service.set_supervision(supervision);
        }
    }
}

pub fn run_supervisor<F: WatchdogFeed, R: StallRecord>(
    mut supervisor: Supervisor<F, R>,
    beats: Receiver<LoopName>,
    check: Duration,
) -> ! {
    let mut next_check = Instant::now() + check;
    loop {
        let now = Instant::now();
        if now >= next_check {
            while let Ok(name) = beats.try_recv() {
                supervisor.beat(name, Instant::now());
            }
            supervisor.check(Instant::now());
            next_check = (next_check + check).max(now + Duration::from_millis(1));
            continue;
        }
        match beats.recv_timeout(next_check - now) {
            Ok(name) => supervisor.beat(name, Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(next_check.saturating_duration_since(Instant::now()));
            }
        }
    }
}

#[cfg(test)]
mod tests;
