use aquarium_core::ports::outbound::SystemHealthProvider;
use esp_idf_svc::sys::{
    esp_get_free_heap_size, esp_wifi_sta_get_rssi, uxTaskGetStackHighWaterMark, ESP_OK,
};

pub struct EspSystemHealth;

impl SystemHealthProvider for EspSystemHealth {
    fn wifi_rssi_dbm(&self) -> Option<i8> {
        let mut rssi: core::ffi::c_int = 0;

        let status = unsafe { esp_wifi_sta_get_rssi(&mut rssi as *mut core::ffi::c_int) };

        (status == ESP_OK).then_some(rssi as i8)
    }

    fn free_heap_kb(&self) -> u32 {
        (unsafe { esp_get_free_heap_size() }) / 1024
    }

    fn min_free_stack_kb(&self) -> u32 {
        (unsafe { uxTaskGetStackHighWaterMark(core::ptr::null_mut()) }) / 1024
    }
}
