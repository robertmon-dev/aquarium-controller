use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::domain::pump::Supervision;
use crate::domain::supervision::{LoopName, WatchdogState};

#[derive(Default)]
struct Feed {
    fed: usize,
    fail: bool,
}

impl WatchdogFeed for Arc<Mutex<Feed>> {
    fn feed(&mut self) -> Result<(), String> {
        let mut feed = self.lock().unwrap();
        if feed.fail {
            return Err("feed failed".into());
        }
        feed.fed += 1;
        Ok(())
    }
}

#[derive(Default)]
struct Record {
    saved: Vec<LoopName>,
    cleared: usize,
}

impl StallRecord for Arc<Mutex<Record>> {
    fn save(&mut self, name: LoopName) {
        self.lock().unwrap().saved.push(name);
    }
    fn clear(&mut self) {
        self.lock().unwrap().cleared += 1;
    }
}

#[derive(Default)]
struct Service(Mutex<Vec<Supervision>>);

impl Supervised for Service {
    fn set_supervision(&self, supervision: Supervision) {
        self.0.lock().unwrap().push(supervision);
    }
}

impl Service {
    fn last(&self) -> Option<Supervision> {
        self.0.lock().unwrap().last().copied()
    }
}

struct Rig {
    supervisor: Supervisor<Arc<Mutex<Feed>>, Arc<Mutex<Record>>>,
    feed: Arc<Mutex<Feed>>,
    record: Arc<Mutex<Record>>,
    service: Arc<Service>,
    slot: WatchdogSlot,
    start: Instant,
}

fn rig(with_feed: bool) -> Rig {
    let feed = Arc::new(Mutex::new(Feed::default()));
    let record = Arc::new(Mutex::new(Record::default()));
    let service = Arc::new(Service::default());
    let slot: WatchdogSlot = Arc::new(Mutex::new(WatchdogDto::UNAVAILABLE));
    let supervisor = Supervisor::new(
        HeartbeatWatch::new(vec![
            (LoopName::Flood, Duration::from_secs(2)),
            (LoopName::Pumps, Duration::from_secs(2)),
        ]),
        with_feed.then(|| Arc::clone(&feed)),
        Arc::clone(&record),
        vec![service.clone() as Arc<dyn Supervised + Send + Sync>],
        Arc::clone(&slot),
    );
    Rig {
        supervisor,
        feed,
        record,
        service,
        slot,
        start: Instant::now(),
    }
}

impl Rig {
    fn at(&self, millis: u64) -> Instant {
        self.start + Duration::from_millis(millis)
    }

    fn both_beat(&mut self, millis: u64) {
        let now = self.at(millis);
        self.supervisor.beat(LoopName::Flood, now);
        self.supervisor.beat(LoopName::Pumps, now);
    }
}

#[test]
fn supervision_is_unavailable_until_the_first_feed() {
    let rig = rig(true);
    assert_eq!(rig.service.last(), Some(Supervision::Unavailable));
}

#[test]
fn healthy_loops_feed_the_watchdog_and_activate_supervision() {
    let mut rig = rig(true);
    rig.both_beat(0);
    rig.supervisor.check(rig.at(500));
    assert_eq!(rig.feed.lock().unwrap().fed, 1);
    assert_eq!(rig.service.last(), Some(Supervision::Active));
    let slot = rig.slot.lock().unwrap().clone();
    assert_eq!(slot.state, WatchdogState::Armed);
    assert_eq!(slot.loops.len(), 2);
}

#[test]
fn a_stall_stops_feeding_saves_the_loop_once_and_drops_supervision() {
    let mut rig = rig(true);
    rig.both_beat(0);
    rig.supervisor.check(rig.at(1));
    rig.supervisor.beat(LoopName::Pumps, rig.at(2000));
    rig.supervisor.check(rig.at(2100));
    rig.supervisor.beat(LoopName::Pumps, rig.at(4000));
    rig.supervisor.check(rig.at(4100));
    assert_eq!(rig.feed.lock().unwrap().fed, 1);
    assert_eq!(rig.record.lock().unwrap().saved, [LoopName::Flood]);
    assert_eq!(rig.service.last(), Some(Supervision::Unavailable));
    assert_eq!(rig.slot.lock().unwrap().state, WatchdogState::Stalled);
}

#[test]
fn a_recovered_loop_clears_the_record_and_feeds_again() {
    let mut rig = rig(true);
    rig.both_beat(0);
    rig.supervisor.check(rig.at(1));
    rig.supervisor.beat(LoopName::Pumps, rig.at(2000));
    rig.supervisor.check(rig.at(2100));
    rig.both_beat(2200);
    rig.supervisor.check(rig.at(2300));
    assert_eq!(rig.record.lock().unwrap().cleared, 1);
    assert_eq!(rig.feed.lock().unwrap().fed, 2);
    assert_eq!(rig.service.last(), Some(Supervision::Active));
    assert_eq!(rig.slot.lock().unwrap().state, WatchdogState::Armed);
}

#[test]
fn a_failed_feed_drops_supervision() {
    let mut rig = rig(true);
    rig.both_beat(0);
    rig.supervisor.check(rig.at(500));
    assert_eq!(rig.service.last(), Some(Supervision::Active));
    assert_eq!(rig.slot.lock().unwrap().state, WatchdogState::Armed);
    rig.feed.lock().unwrap().fail = true;
    rig.both_beat(1000);
    rig.supervisor.check(rig.at(1500));
    assert_eq!(rig.service.last(), Some(Supervision::Unavailable));
    assert_eq!(rig.slot.lock().unwrap().state, WatchdogState::Unavailable);
}

#[test]
fn without_a_task_watchdog_loops_are_still_reported() {
    let mut rig = rig(false);
    rig.both_beat(0);
    rig.supervisor.check(rig.at(500));
    assert_eq!(rig.service.last(), Some(Supervision::Unavailable));
    let slot = rig.slot.lock().unwrap().clone();
    assert_eq!(slot.state, WatchdogState::Unavailable);
    assert_eq!(slot.loops.len(), 2);
}

#[test]
fn supervision_waits_for_every_registered_loop_to_beat() {
    let mut rig = rig(true);
    let start = rig.start;
    rig.supervisor
        .register(LoopName::Flood, start, Duration::from_secs(30));
    rig.supervisor
        .register(LoopName::Pumps, start, Duration::from_secs(30));
    rig.supervisor.check(rig.at(500));
    assert_eq!(rig.feed.lock().unwrap().fed, 1);
    assert_eq!(rig.service.last(), Some(Supervision::Unavailable));
    assert_eq!(rig.slot.lock().unwrap().state, WatchdogState::Armed);
    rig.supervisor.beat(LoopName::Flood, rig.at(600));
    rig.supervisor.check(rig.at(700));
    assert_eq!(rig.service.last(), Some(Supervision::Unavailable));
    rig.supervisor.beat(LoopName::Pumps, rig.at(800));
    rig.supervisor.check(rig.at(900));
    assert_eq!(rig.service.last(), Some(Supervision::Active));
}

#[test]
fn a_loop_that_never_beats_stops_the_feed_and_is_recorded() {
    let mut rig = rig(true);
    let start = rig.start;
    rig.supervisor
        .register(LoopName::Flood, start, Duration::from_secs(30));
    rig.supervisor
        .register(LoopName::Pumps, start, Duration::from_secs(30));
    for millis in (0..32_000).step_by(1000) {
        rig.supervisor.beat(LoopName::Flood, rig.at(millis));
        rig.supervisor.check(rig.at(millis + 500));
    }
    let fed = rig.feed.lock().unwrap().fed;
    rig.supervisor.beat(LoopName::Flood, rig.at(32_000));
    rig.supervisor.check(rig.at(32_500));
    assert_eq!(rig.feed.lock().unwrap().fed, fed);
    assert_eq!(rig.record.lock().unwrap().saved, [LoopName::Pumps]);
    assert_eq!(rig.slot.lock().unwrap().state, WatchdogState::Stalled);
}
