use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::{self, EspError};
use std::future::Future;
use std::time::Duration;
use tokio::time::MissedTickBehavior;
use tracing::{error, info};

const HEALTH_INTERVAL: Duration = Duration::from_secs(30);
const NVS_ALARM_INTERVAL: Duration = Duration::from_secs(30);

fn log_health(task: &str) {
    unsafe {
        let stack_free = sys::uxTaskGetStackHighWaterMark(core::ptr::null_mut());
        let internal_free = sys::heap_caps_get_free_size(sys::MALLOC_CAP_INTERNAL);
        let internal_min_free = sys::heap_caps_get_minimum_free_size(sys::MALLOC_CAP_INTERNAL);

        let internal_largest_block =
            sys::heap_caps_get_largest_free_block(sys::MALLOC_CAP_INTERNAL | sys::MALLOC_CAP_8BIT);

        if stack_free < 16384 {
            error!(task, stack_free, "task stack headroom is low");
        }

        info!(
            task,
            stack_free, internal_free, internal_min_free, internal_largest_block, "health"
        );
    }
}

pub(super) async fn health_watch(task: &'static str) {
    let mut ticker = tokio::time::interval(HEALTH_INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        log_health(task);
    }
}

pub(super) fn nvs() -> (
    Option<EspDefaultNvsPartition>,
    Option<impl Future<Output = ()>>,
) {
    match EspDefaultNvsPartition::take_with(false) {
        Ok(partition) => (Some(partition), None),
        Err(error) => (None, Some(nvs_unavailable_alarm(error))),
    }
}

async fn nvs_unavailable_alarm(error: EspError) {
    let mut ticker = tokio::time::interval(NVS_ALARM_INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        ticker.tick().await;
        error!(
            %error,
            "NVS partition unusable and left untouched: defaults in use, nothing is saved, \
             pump and barrel automation stopped, CO2 locked; erase it deliberately as described \
             in the README"
        );
    }
}
