use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aquarium_controller::adapters::outbound::stall_record::RtcStallRecord;
use aquarium_controller::infrastructure::worker::spawn_worker;
use aquarium_controller::settings::Settings;
use aquarium_core::application::heater::OUTPUT_RETRY;
use aquarium_core::application::supervision::{
    run_supervisor, Heartbeat, HeartbeatWatch, Supervisor, WatchdogSlot,
};
use aquarium_core::domain::pump::Supervision;
use aquarium_core::domain::supervision::{LastReset, LoopName, WatchdogDto};
use aquarium_core::ports::outbound::{Supervised, WatchdogFeed};
use esp_idf_hal::task::thread::MallocCap;
use esp_idf_hal::task::watchdog::{TWDTConfig, TWDTDriver, WatchdogSubscription, TWDT};
use tracing::{error, info, warn};

use super::control::FLOOD_POLL;

const SETTINGS: &Settings = &crate::SETTINGS;
const FAST: Duration = SETTINGS.watchdog.fast_budget;
const LIGHTING: Duration = SETTINGS.lighting.update_interval.saturating_mul(2);
const SUMP_LIGHT: Duration = SETTINGS.watchdog.sump_light_beat.saturating_mul(2);
const QUEUE: usize = 32;

const BUDGETS: [(LoopName, Duration); 11] = [
    (LoopName::Flood, FAST),
    (LoopName::Heaters, FAST),
    (LoopName::Co2, FAST),
    (LoopName::Pumps, FAST),
    (LoopName::Reservoir, FAST),
    (LoopName::Levels, FAST),
    (LoopName::Floats, FAST),
    (LoopName::Telemetry, SETTINGS.watchdog.telemetry_budget),
    (LoopName::Lighting, LIGHTING),
    (LoopName::SumpLight, SUMP_LIGHT),
    (LoopName::Debug, FAST),
];

const fn shorter(period: Duration, budget: Duration) -> bool {
    period.as_nanos() < budget.as_nanos()
}

const _: () = assert!(
    !shorter(FAST, SETTINGS.watchdog.check),
    "budgets cannot be shorter than the check"
);
const _: () = assert!(
    !shorter(SETTINGS.watchdog.telemetry_budget, SETTINGS.watchdog.check),
    "the telemetry budget cannot be shorter than the check"
);
const _: () = assert!(
    !shorter(LIGHTING, SETTINGS.watchdog.check),
    "the lighting budget cannot be shorter than the check"
);
const _: () = assert!(
    !shorter(SUMP_LIGHT, SETTINGS.watchdog.check),
    "the sump light budget cannot be shorter than the check"
);
const _: () = assert!(
    shorter(SETTINGS.watchdog.check, SETTINGS.watchdog.timeout),
    "the check must beat the task watchdog timeout"
);
const _: () = assert!(
    shorter(FLOOD_POLL, FAST),
    "the flood loop must beat within its budget"
);
const _: () = assert!(
    shorter(OUTPUT_RETRY, FAST),
    "the heater loop must beat within its budget"
);
const _: () = assert!(
    shorter(SETTINGS.co2.stale_check, FAST),
    "the CO2 stale check must beat within its budget"
);
const _: () = assert!(
    shorter(SETTINGS.debug.interlock_interval, FAST),
    "the debug loop must beat within its budget"
);
const _: () = assert!(
    shorter(SETTINGS.pumps.timing.tick, FAST),
    "the pump loop must beat within its budget"
);
const _: () = assert!(
    shorter(SETTINGS.reservoir.timing.tick, FAST),
    "the barrel loop must beat within its budget"
);
const _: () = assert!(
    shorter(SETTINGS.sensors.level.poll_interval, FAST),
    "the level loop must beat within its budget"
);
const _: () = assert!(
    shorter(SETTINGS.sensors.floats.poll_interval, FAST),
    "the float loop must beat within its budget"
);
const _: () = assert!(
    shorter(
        SETTINGS.sensors.read_interval,
        SETTINGS.watchdog.telemetry_budget
    ),
    "telemetry must sample within its budget"
);

pub(super) fn log_last_reset(last_reset: &LastReset) {
    if last_reset.reason.is_unexpected() {
        warn!(
            reason = ?last_reset.reason,
            stalled_loop = ?last_reset.stalled_loop,
            "Restarted unexpectedly"
        );
    } else {
        info!(reason = ?last_reset.reason, "Restart reason");
    }
}

struct TwdtFeed<'a>(WatchdogSubscription<'a>);

impl WatchdogFeed for TwdtFeed<'_> {
    fn feed(&mut self) -> Result<(), String> {
        self.0.feed().map_err(|error| error.to_string())
    }
}

pub(super) struct Heartbeats {
    sender: SyncSender<LoopName>,
    receiver: Receiver<LoopName>,
    slot: WatchdogSlot,
}

impl Heartbeats {
    pub fn new() -> Self {
        let (sender, receiver) = sync_channel(QUEUE);
        Self {
            sender,
            receiver,
            slot: Arc::new(Mutex::new(WatchdogDto::UNAVAILABLE)),
        }
    }

    pub fn heartbeat(&self, name: LoopName) -> Heartbeat {
        Heartbeat::new(name, self.sender.clone())
    }

    pub fn slot(&self) -> WatchdogSlot {
        Arc::clone(&self.slot)
    }

    pub fn spawn(
        self,
        twdt: TWDT<'static>,
        supervised: Vec<Arc<dyn Supervised + Send + Sync>>,
        expected: Vec<LoopName>,
    ) {
        let Self { receiver, slot, .. } = self;
        for service in &supervised {
            service.set_supervision(Supervision::Unavailable);
        }
        let started = spawn_worker(
            c"heartbeat",
            MallocCap::Spiram,
            SETTINGS.watchdog.stack_size,
            move || {
                let config = TWDTConfig {
                    duration: SETTINGS.watchdog.timeout,
                    panic_on_trigger: true,
                    subscribed_idle_tasks: Default::default(),
                };
                let mut driver = TWDTDriver::new(twdt, &config)
                    .inspect_err(|error| {
                        error!(%error, "Watchdog unavailable, pump and barrel supervision unavailable");
                    })
                    .ok();
                let feed = driver.as_mut().and_then(|driver| {
                    driver
                        .watch_current_task()
                        .inspect_err(|error| {
                            error!(%error, "Watchdog could not watch the heartbeat thread");
                        })
                        .ok()
                        .map(TwdtFeed)
                });
                if feed.is_some() {
                    info!(
                        timeout_s = SETTINGS.watchdog.timeout.as_secs(),
                        "Watchdog armed on the heartbeat thread"
                    );
                }
                let watch = HeartbeatWatch::new(BUDGETS.to_vec());
                let mut supervisor = Supervisor::new(watch, feed, RtcStallRecord, supervised, slot);
                let armed_at = Instant::now();
                for name in expected {
                    supervisor.register(name, armed_at, SETTINGS.watchdog.startup_grace);
                }
                run_supervisor(supervisor, receiver, SETTINGS.watchdog.check)
            },
        );
        if let Err(error) = started {
            error!(%error, "Heartbeat thread did not start, pump and barrel supervision unavailable");
        }
    }
}
