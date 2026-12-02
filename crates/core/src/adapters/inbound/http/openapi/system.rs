use crate::domain::metrics::SystemHealthDto;

#[utoipa::path(
    get,
    path = "/api/health",
    tag = "system",
    summary = "Device health",
    description = "The `system_health` block of the telemetry snapshot. Includes uptime, WiFi RSSI, free heap, the lowest free stack of the main task since boot and the current unreadable or damaged NVS records.",
    responses((status = 200, description = "Device health", body = SystemHealthDto))
)]
pub(super) fn get_health() {}
