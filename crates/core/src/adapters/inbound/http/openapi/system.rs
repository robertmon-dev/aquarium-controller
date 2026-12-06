use crate::domain::metrics::SystemHealthDto;

#[utoipa::path(
    get,
    path = "/api/health",
    tag = "system",
    summary = "Device health",
    description = "The `system_health` block of the telemetry snapshot. Includes uptime, WiFi RSSI, free heap, the lowest free stack of the main task since boot and the current unreadable or damaged NVS records, why the controller last restarted (with the stalled loop after a watchdog reset) and the watchdog state with each supervised loop's silence, longest silence and budget.",
    responses((status = 200, description = "Device health", body = SystemHealthDto))
)]
pub(super) fn get_health() {}
