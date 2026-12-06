use aquarium_core::domain::supervision::{LastReset, ResetReason};
use esp_idf_svc::sys::{self, esp_random, esp_reset_reason};

use crate::adapters::outbound::stall_record::RtcStallRecord;

pub fn last_reset() -> LastReset {
    let reported = reason(unsafe { esp_reset_reason() });
    let noted = RtcStallRecord::take()
        .filter(|_| matches!(reported, ResetReason::TaskWatchdog | ResetReason::Panic));
    LastReset {
        reason: if noted.is_some() {
            ResetReason::TaskWatchdog
        } else {
            reported
        },
        stalled_loop: noted,
        boot_id: unsafe { esp_random() },
    }
}

fn reason(raw: sys::esp_reset_reason_t) -> ResetReason {
    match raw {
        sys::esp_reset_reason_t_ESP_RST_POWERON => ResetReason::PowerOn,
        sys::esp_reset_reason_t_ESP_RST_EXT => ResetReason::External,
        sys::esp_reset_reason_t_ESP_RST_USB => ResetReason::External,
        sys::esp_reset_reason_t_ESP_RST_JTAG => ResetReason::External,
        sys::esp_reset_reason_t_ESP_RST_SW => ResetReason::Software,
        sys::esp_reset_reason_t_ESP_RST_PANIC => ResetReason::Panic,
        sys::esp_reset_reason_t_ESP_RST_INT_WDT => ResetReason::InterruptWatchdog,
        sys::esp_reset_reason_t_ESP_RST_TASK_WDT => ResetReason::TaskWatchdog,
        sys::esp_reset_reason_t_ESP_RST_WDT => ResetReason::OtherWatchdog,
        sys::esp_reset_reason_t_ESP_RST_DEEPSLEEP => ResetReason::DeepSleep,
        sys::esp_reset_reason_t_ESP_RST_BROWNOUT => ResetReason::Brownout,
        sys::esp_reset_reason_t_ESP_RST_PWR_GLITCH => ResetReason::Brownout,
        sys::esp_reset_reason_t_ESP_RST_CPU_LOCKUP => ResetReason::Panic,
        _ => ResetReason::Unknown,
    }
}
