use crate::domain::supervision::{LastReset, WatchdogDto};

pub trait SystemHealthProvider {
    fn wifi_rssi_dbm(&self) -> Option<i8>;
    fn free_heap_kb(&self) -> u32;
    fn min_free_stack_kb(&self) -> u32;
    fn last_reset(&self) -> Option<LastReset> {
        None
    }
    fn watchdog(&self) -> Option<WatchdogDto> {
        None
    }
}
