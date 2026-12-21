use std::time::Instant;

use request_signing::{encode_hex, BOOT_LEN};
use serde::Serialize;

pub const WINDOW_S: u32 = 30;

#[derive(Debug, Clone, Copy)]
pub struct DeviceClock {
    boot: [u8; BOOT_LEN],
    started: Instant,
}

impl DeviceClock {
    pub fn new(boot: [u8; BOOT_LEN]) -> Self {
        Self {
            boot,
            started: Instant::now(),
        }
    }

    pub fn now(&self) -> u32 {
        u32::try_from(self.started.elapsed().as_secs()).unwrap_or(u32::MAX)
    }

    pub fn is_fresh(&self, boot: &[u8; BOOT_LEN], ts: u32) -> bool {
        self.fresh_at(self.now(), boot, ts)
    }

    fn fresh_at(&self, now: u32, boot: &[u8; BOOT_LEN], ts: u32) -> bool {
        *boot == self.boot && now.abs_diff(ts) <= WINDOW_S
    }

    pub fn dto(&self) -> ClockDto {
        ClockDto {
            boot: encode_hex(&self.boot),
            now: self.now(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct ClockDto {
    pub boot: String,
    pub now: u32,
}

#[cfg(test)]
mod tests;
