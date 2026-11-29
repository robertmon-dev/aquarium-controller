use std::cell::RefCell;
use std::sync::Arc;

use core::time::Duration;
use tokio::time::Instant;

use super::*;
use crate::adapters::outbound::memory::InMemoryWaterLevelStore;
use crate::domain::water::{ExpanderState, ExpanderStatus, WaterLevelRole, WaterLevelState};
use crate::ports::outbound::WaterLevelSource;
use crate::protocol::mcp23017::fake::FakeMcp23017;
use crate::protocol::mcp23017::{Expander, ExpanderConfig, LevelPins};

const CONFIG: ExpanderConfig = ExpanderConfig::new(0x7F7F, 0x7F7F);
const PINS: [u8; WaterLevelRole::COUNT] = [0, 1, 2, 3, 4, 5, 6, 8];
const TICK: Duration = Duration::from_millis(100);
const RETRY_MIN: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(10);
const STALE: Duration = Duration::from_secs(1);
const FILTER: FilterConfig = FilterConfig {
    debounce_samples: 3,
    flap_window_samples: 1_000,
    flap_max_transitions: u8::MAX,
};
const ALL_DRY: u16 = 0xFFFF;
const FLOATING_LOW: u16 = 0x0000;

#[derive(Default)]
struct Recorder {
    published: RefCell<Vec<WaterLevelSnapshot>>,
    expander: RefCell<Option<ExpanderStatus>>,
}

impl WaterLevelSink for &Recorder {
    fn publish(&self, snapshot: WaterLevelSnapshot) {
        self.published.borrow_mut().push(snapshot);
    }

    fn report_expander(&self, status: ExpanderStatus) {
        *self.expander.borrow_mut() = Some(status);
    }
}

struct Bench<S> {
    sampler: WaterLevelSampler<LevelPins<FakeMcp23017>, S>,
    now: Instant,
}

impl<S: WaterLevelSink> Bench<S> {
    fn new(chip: &FakeMcp23017, sink: S) -> Self {
        let now = Instant::now();
        let expander = Expander::new(chip.clone(), CONFIG, RETRY_MIN, RETRY_MAX, now);
        Self {
            sampler: WaterLevelSampler::new(
                LevelPins::new(expander, PINS),
                sink,
                Polarity::ActiveLow,
                FILTER,
                STALE,
            ),
            now,
        }
    }

    fn ticks(&mut self, count: usize) {
        for _ in 0..count {
            self.sampler.tick_at(self.now);
            self.now += TICK;
        }
    }
}

#[test]
fn a_boot_without_the_expander_publishes_nothing_and_reports_it_unreachable() {
    let chip = FakeMcp23017::new();
    chip.unplug();
    let store = Arc::new(InMemoryWaterLevelStore::new());
    let mut bench = Bench::new(&chip, Arc::clone(&store));

    bench.ticks(20);

    assert_eq!(store.levels(), None);
    assert_eq!(
        store.expander(),
        Some(ExpanderStatus {
            state: ExpanderState::Unreachable,
            restores: 0
        })
    );
}

#[test]
fn an_expander_plugged_in_later_publishes_once_the_filters_settle() {
    let chip = FakeMcp23017::new();
    chip.unplug();
    chip.set_inputs(ALL_DRY);
    let recorder = Recorder::default();
    let mut bench = Bench::new(&chip, &recorder);

    bench.ticks(5);
    chip.plug();
    bench.ticks(5);
    assert!(
        recorder.published.borrow().is_empty(),
        "the retry is not due before 1 s"
    );

    bench.ticks(3);
    assert_eq!(recorder.published.borrow().len(), 1);
    assert_eq!(
        *recorder.expander.borrow(),
        Some(ExpanderStatus {
            state: ExpanderState::Ready,
            restores: 0
        })
    );
}

#[test]
fn a_reset_never_lets_floating_lines_through() {
    let chip = FakeMcp23017::new();
    chip.set_inputs(ALL_DRY);
    let recorder = Recorder::default();
    let mut bench = Bench::new(&chip, &recorder);
    bench.ticks(5);
    let before = recorder.published.borrow().len();

    chip.power_on_reset();
    chip.set_inputs(FLOATING_LOW);
    bench.ticks(1);
    chip.set_inputs(ALL_DRY);

    let mut gap = 1;
    while recorder.published.borrow().len() == before {
        bench.ticks(1);
        gap += 1;
        assert!(gap <= 10, "publishing never resumed");
    }

    assert_eq!(
        gap,
        usize::from(FILTER.debounce_samples) + 1,
        "gap of {gap} ticks"
    );
    assert!(recorder
        .published
        .borrow()
        .iter()
        .all(|snapshot| WaterLevelRole::ALL
            .iter()
            .all(|role| snapshot.get(*role).state == WaterLevelState::Dry)));
    assert_eq!(
        *recorder.expander.borrow(),
        Some(ExpanderStatus {
            state: ExpanderState::Ready,
            restores: 1
        })
    );
}

#[test]
fn the_expander_status_reported_is_the_one_after_the_read() {
    let chip = FakeMcp23017::new();
    chip.set_inputs(ALL_DRY);
    let recorder = Recorder::default();
    let mut bench = Bench::new(&chip, &recorder);

    bench.ticks(1);

    assert_eq!(
        *recorder.expander.borrow(),
        Some(ExpanderStatus {
            state: ExpanderState::Ready,
            restores: 0
        })
    );
}
