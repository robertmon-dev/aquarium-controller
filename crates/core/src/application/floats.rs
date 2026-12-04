use core::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::domain::floats::{FloatInput, FloatRole, FloatSnapshot};
use crate::domain::water::WaterLevelState;
use crate::ports::outbound::{FloatPins, FloatSample, FloatSink, PinsFault};
use crate::protocol::xkc_y25::{interpret, FilterConfig, LevelFilter, Polarity};

pub struct FloatSampler<P, S> {
    pins: P,
    sink: S,
    polarity: Polarity,
    config: FilterConfig,
    filters: [LevelFilter; FloatRole::COUNT],
    stale_after: Duration,
    last_read: Option<Instant>,
    read_failing: bool,
}

impl<P: FloatPins, S: FloatSink> FloatSampler<P, S> {
    pub fn new(
        pins: P,
        sink: S,
        polarity: Polarity,
        config: FilterConfig,
        stale_after: Duration,
    ) -> Self {
        Self {
            pins,
            sink,
            polarity,
            config,
            filters: Self::unsettled(config),
            stale_after,
            last_read: None,
            read_failing: false,
        }
    }

    pub fn tick(&mut self) {
        self.tick_at(Instant::now());
    }

    pub fn tick_at(&mut self, now: Instant) {
        let read = self.pins.read_raw(now);
        if let Some(status) = self.pins.expander() {
            self.sink.report_expander(status);
        }

        let raw = match read {
            Ok(raw) => {
                if self.read_failing {
                    tracing::info!("float inputs readable again");
                    self.read_failing = false;
                }
                raw
            }
            Err(fault) => {
                if fault == PinsFault::Reset {
                    self.filters = Self::unsettled(self.config);
                }
                if !self.read_failing {
                    tracing::warn!(?fault, "float inputs unreadable");
                    self.read_failing = true;
                }
                return;
            }
        };

        if self
            .last_read
            .is_some_and(|at| now.saturating_duration_since(at) >= self.stale_after)
        {
            self.filters = Self::unsettled(self.config);
        }
        self.last_read = Some(now);

        let mut floats = FloatSnapshot::default();
        for (role, pin_high) in raw {
            let filter = &mut self.filters[role.index()];
            filter.push(interpret(pin_high, self.polarity));
            floats.tripped[role.index()] =
                filter.state() != WaterLevelState::Wet || filter.is_faulty();
        }

        if self.filters.iter().all(LevelFilter::is_settled) {
            self.sink.publish(floats);
        }
    }

    fn unsettled(config: FilterConfig) -> [LevelFilter; FloatRole::COUNT] {
        FloatRole::ALL.map(|_| LevelFilter::unsettled(config))
    }
}

#[derive(Clone, Default)]
pub struct FloatFeed {
    source: Option<(watch::Receiver<Option<FloatSample>>, Duration)>,
}

impl FloatFeed {
    pub fn new(samples: watch::Receiver<Option<FloatSample>>, stale_after: Duration) -> Self {
        Self {
            source: Some((samples, stale_after)),
        }
    }

    pub const fn fitted(&self) -> bool {
        self.source.is_some()
    }

    pub fn input(&self, now: Instant) -> FloatInput {
        let Some((samples, stale_after)) = &self.source else {
            return FloatInput::NotFitted;
        };
        match *samples.borrow() {
            Some(sample) if now.saturating_duration_since(sample.measured_at) < *stale_after => {
                FloatInput::Reading(sample.floats)
            }
            _ => FloatInput::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests;
