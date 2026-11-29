use crate::domain::metrics::SystemHealthDto;

#[utoipa::path(
    get,
    path = "/api/health",
    tag = "system",
    summary = "Device health",
    description = "Uptime, WiFi RSSI and free heap: the `system_health` block of the telemetry snapshot.",
    responses((status = 200, description = "Device health", body = SystemHealthDto))
)]
pub(super) fn get_health() {}
