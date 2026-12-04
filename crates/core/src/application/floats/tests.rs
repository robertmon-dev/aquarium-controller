use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::*;
use crate::domain::floats::{FloatInput, FloatRole, FloatSnapshot};
use crate::ports::outbound::PinsFault;

#[derive(Clone, Default)]
struct Pins(Rc<RefCell<([bool; FloatRole::COUNT], bool)>>);

impl FloatPins for Pins {
    fn read_raw(
        &mut self,
        _now: Instant,
    ) -> Result<[(FloatRole, bool); FloatRole::COUNT], PinsFault> {
        let (high, failing) = *self.0.borrow();
        if failing {
            return Err(PinsFault::Unavailable);
        }
        Ok(FloatRole::ALL.map(|role| (role, high[role.index()])))
    }
}

#[derive(Default)]
struct Sink(RefCell<Vec<FloatSnapshot>>);

impl FloatSink for &Sink {
    fn publish(&self, floats: FloatSnapshot) {
        self.0.borrow_mut().push(floats);
    }
}

const TWO: FilterConfig = FilterConfig {
    debounce_samples: 2,
    flap_window_samples: 1_000,
    flap_max_transitions: u8::MAX,
};

#[test]
fn an_open_contact_reads_as_a_tripped_float_after_the_debounce() {
    let pins = Pins::default();
    let sink = Sink::default();
    let mut sampler = FloatSampler::new(
        pins.clone(),
        &sink,
        Polarity::ActiveLow,
        TWO,
        Duration::from_secs(1),
    );
    let start = Instant::now();
    sampler.tick_at(start);
    sampler.tick_at(start);
    assert_eq!(sink.0.borrow().last(), Some(&FloatSnapshot::default()));

    pins.0.borrow_mut().0[FloatRole::SumpMin.index()] = true;
    sampler.tick_at(start);
    sampler.tick_at(start);
    assert_eq!(
        sink.0.borrow().last(),
        Some(&FloatSnapshot::with(&[FloatRole::SumpMin]))
    );
}

#[test]
fn a_failed_read_publishes_nothing() {
    let pins = Pins::default();
    pins.0.borrow_mut().1 = true;
    let sink = Sink::default();
    let mut sampler = FloatSampler::new(
        pins,
        &sink,
        Polarity::ActiveLow,
        TWO,
        Duration::from_secs(1),
    );
    sampler.tick_at(Instant::now());
    assert!(sink.0.borrow().is_empty());
}

#[test]
fn the_feed_ages_out_stale_samples() {
    let now = Instant::now();
    assert_eq!(FloatFeed::default().input(now), FloatInput::NotFitted);

    let (tx, rx) = watch::channel(None);
    let feed = FloatFeed::new(rx, Duration::from_secs(1));
    assert_eq!(feed.input(now), FloatInput::Unavailable);

    let floats = FloatSnapshot::with(&[FloatRole::SumpMax]);
    tx.send_replace(Some(FloatSample {
        floats,
        measured_at: now,
    }));
    assert_eq!(feed.input(now), FloatInput::Reading(floats));
    assert_eq!(
        feed.input(now + Duration::from_secs(1)),
        FloatInput::Unavailable
    );
}
