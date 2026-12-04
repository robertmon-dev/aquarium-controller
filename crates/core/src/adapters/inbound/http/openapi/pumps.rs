use utoipa::ToSchema;

use crate::adapters::inbound::http::handlers::pumps::{SetPumpOverrideRequest, StartTopOffRequest};
use crate::domain::pump::{
    ChannelStatus, PumpId, PumpSettings, PumpSettingsPatch, PumpsStatus, WaterChangePlan,
};

#[derive(ToSchema)]
#[schema(rename_all = "snake_case")]
pub(super) enum OverridablePump {
    Return,
    Uv,
}

#[utoipa::path(
    get,
    path = "/api/pumps",
    tag = "pumps",
    summary = "Pump status",
    description = "The four channels, the running operation, the last top-off and water change, and the last skipped window.",
    responses((status = 200, description = "Pump status", body = PumpsStatus))
)]
pub(super) fn get_pumps() {}

#[utoipa::path(
    get,
    path = "/api/pumps/settings",
    tag = "pumps",
    summary = "Pump settings",
    description = "Top-off and water-change cron windows, flow rates, resume window, refill-stop sensor, minimum gap between water changes and usable reservoir volume.",
    responses((status = 200, description = "Stored settings", body = PumpSettings))
)]
pub(super) fn get_pump_settings() {}

#[utoipa::path(
    patch,
    path = "/api/pumps/settings",
    tag = "pumps",
    summary = "Update the pump settings",
    description = "Partial update, merged and validated as a whole. For `refill_stop_sensor`, `reservoir_ready_l` and `sump_buffer_l`, leaving the field out keeps it and `null` clears it. A change after which a stored water-change window would drain more than `reservoir_ready_l` or `sump_buffer_l` holds is refused.",
    request_body = PumpSettingsPatch,
    responses(
        (status = 200, description = "Stored settings", body = PumpSettings),
        (status = 400, description = "A value the device rejects", content_type = "text/plain", body = String),
        (status = 500, description = "The settings could not be written to NVS", content_type = "text/plain", body = String)
    )
)]
pub(super) fn patch_pump_settings() {}

#[utoipa::path(
    put,
    path = "/api/pumps/{id}/override",
    tag = "pumps",
    summary = "Force a pump channel off",
    description = "`duration_s` is required for `return` (60-7200 s) and optional for `uv` (60-2592000 s; without it the override lasts until cleared). While the return pump is forced off the makeup pump is blocked and top-offs and water changes do not start.",
    params(("id" = OverridablePump, Path, description = "Channel that takes overrides")),
    request_body = SetPumpOverrideRequest,
    responses(
        (status = 200, description = "Channel status", body = ChannelStatus),
        (status = 400, description = "A missing or out-of-range duration", content_type = "text/plain", body = String),
        (status = 404, description = "`makeup` or `drain`, which take no overrides", content_type = "text/plain", body = String),
        (status = 500, description = "The override could not be stored", content_type = "text/plain", body = String),
        (status = 503, description = "Pump control is not running, so nothing would carry the override out", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_pump_override() {}

#[utoipa::path(
    delete,
    path = "/api/pumps/{id}/override",
    tag = "pumps",
    summary = "Clear a pump override",
    params(("id" = OverridablePump, Path, description = "Channel that takes overrides")),
    responses(
        (status = 204, description = "Override cleared"),
        (status = 404, description = "`makeup` or `drain`, which take no overrides", content_type = "text/plain", body = String),
        (status = 500, description = "The change could not be stored", content_type = "text/plain", body = String)
    )
)]
pub(super) fn clear_pump_override() {}

#[utoipa::path(
    post,
    path = "/api/pumps/{id}/runtime/reset",
    tag = "pumps",
    summary = "Zero a runtime counter",
    params(("id" = PumpId, Path, description = "Channel")),
    responses((status = 204, description = "Counter zeroed"))
)]
pub(super) fn reset_pump_runtime() {}

#[utoipa::path(
    post,
    path = "/api/pumps/top-off",
    tag = "pumps",
    summary = "Start a top-off",
    request_body = StartTopOffRequest,
    responses(
        (status = 202, description = "Accepted"),
        (status = 400, description = "An invalid duration", content_type = "text/plain", body = String),
        (status = 409, description = "Another pump operation is running", content_type = "text/plain", body = String),
        (status = 423, description = "Blocked; the body names the reason, e.g. `the sump is full`", content_type = "text/plain", body = String),
        (status = 503, description = "The operation could not be recorded", content_type = "text/plain", body = String)
    )
)]
pub(super) fn start_top_off() {}

#[utoipa::path(
    post,
    path = "/api/pumps/top-off/resume",
    tag = "pumps",
    summary = "Resume a suspended top-off",
    responses(
        (status = 202, description = "Accepted"),
        (status = 409, description = "None is suspended, or another operation is running", content_type = "text/plain", body = String),
        (status = 423, description = "Blocked; the body names the reason", content_type = "text/plain", body = String),
        (status = 503, description = "The operation could not be recorded", content_type = "text/plain", body = String)
    )
)]
pub(super) fn resume_top_off() {}

#[utoipa::path(
    delete,
    path = "/api/pumps/top-off",
    tag = "pumps",
    summary = "Cancel the top-off",
    responses(
        (status = 204, description = "Cancelled"),
        (status = 503, description = "Cancelled, but not recorded; the controller keeps retrying", content_type = "text/plain", body = String)
    )
)]
pub(super) fn cancel_top_off() {}

#[utoipa::path(
    post,
    path = "/api/water-change",
    tag = "pumps",
    summary = "Start a water change",
    description = "Runs from `drain_s`, `settle_s` and `refill_s`. Needs a wet, healthy `reservoir_ready` sensor and respects `min_water_change_gap_h`.",
    request_body = WaterChangePlan,
    responses(
        (status = 202, description = "Accepted"),
        (status = 400, description = "An invalid plan, or a drain larger than `reservoir_ready_l` or `sump_buffer_l`", content_type = "text/plain", body = String),
        (status = 409, description = "Another pump operation is running", content_type = "text/plain", body = String),
        (status = 423, description = "Blocked, or water levels are unavailable; the body names the reason", content_type = "text/plain", body = String),
        (status = 503, description = "The operation could not be recorded", content_type = "text/plain", body = String)
    )
)]
pub(super) fn start_water_change() {}

#[utoipa::path(
    post,
    path = "/api/water-change/resume",
    tag = "pumps",
    summary = "Resume a suspended water change",
    responses(
        (status = 202, description = "Accepted"),
        (status = 409, description = "None is suspended, or another operation is running", content_type = "text/plain", body = String),
        (status = 423, description = "Blocked; the body names the reason", content_type = "text/plain", body = String),
        (status = 503, description = "The operation could not be recorded", content_type = "text/plain", body = String)
    )
)]
pub(super) fn resume_water_change() {}

#[utoipa::path(
    delete,
    path = "/api/water-change",
    tag = "pumps",
    summary = "Cancel the water change",
    responses(
        (status = 204, description = "Cancelled"),
        (status = 503, description = "Cancelled, but not recorded; the controller keeps retrying", content_type = "text/plain", body = String)
    )
)]
pub(super) fn cancel_water_change() {}

#[utoipa::path(
    delete,
    path = "/api/flood/alarm",
    tag = "pumps",
    summary = "Acknowledge the flood lockout",
    description = "Clears the persistent pump lockout once both flood zones report dry.",
    responses(
        (status = 204, description = "Lockout cleared"),
        (status = 423, description = "A flood probe is still wet, or no probe reading has arrived since boot; the body says which", content_type = "text/plain", body = String),
        (status = 503, description = "The acknowledgement could not be stored", content_type = "text/plain", body = String)
    )
)]
pub(super) fn reset_flood_alarm() {}
