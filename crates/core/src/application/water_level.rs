use core::time::Duration;

use tokio::time::Instant;

use crate::domain::water::{WaterLevelReading, WaterLevelRole, WaterLevelSnapshot};
use crate::ports::outbound::water_level::{PinsFault, WaterLevelPins, WaterLevelSink};
use crate::protocol::xkc_y25::{interpret, FilterConfig, LevelFilter, Polarity};

pub struct WaterLevelSampler<P, S> {
    pins: P,
    sink: S,
    polarity: Polarity,
    config: FilterConfig,
    filters: [LevelFilter; WaterLevelRole::COUNT],
    stale_after: Duration,
    last_read: Option<Instant>,
    read_failing: bool,
}

impl<P, S> WaterLevelSampler<P, S>
where
    P: WaterLevelPins,
    S: WaterLevelSink,
{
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
                    tracing::info!("water level inputs readable again");
                    self.read_failing = false;
                }
                raw
            }
            Err(fault) => {
                if fault == PinsFault::Reset {
                    self.restart_filters();
                }
                if !self.read_failing {
                    tracing::warn!(?fault, "water level inputs unreadable");
                    self.read_failing = true;
                }
                return;
            }
        };

        if self
            .last_read
            .is_some_and(|at| now.saturating_duration_since(at) >= self.stale_after)
        {
            self.restart_filters();
        }
        self.last_read = Some(now);

        let mut snapshot = WaterLevelSnapshot::dry();

        for (role, pin_high) in raw {
            let filter = &mut self.filters[role.index()];
            filter.push(interpret(pin_high, self.polarity));

            snapshot.sensors[role.index()] = WaterLevelReading {
                role,
                state: filter.state(),
                faulty: filter.is_faulty(),
            };
        }

        if self.filters.iter().all(LevelFilter::is_settled) {
            self.sink.publish(snapshot.with_plausibility());
        }
    }

    fn restart_filters(&mut self) {
        self.filters = Self::unsettled(self.config);
    }

    fn unsettled(config: FilterConfig) -> [LevelFilter; WaterLevelRole::COUNT] {
        WaterLevelRole::ALL.map(|_| LevelFilter::unsettled(config))
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod expander_tests;
