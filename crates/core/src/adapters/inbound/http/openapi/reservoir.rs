use crate::adapters::inbound::http::handlers::reservoir::SetReservoirOverrideRequest;
use crate::domain::reservoir::{
    OverrideTarget, ReservoirChannel, ReservoirSettings, ReservoirSettingsPatch, ReservoirStatus,
};

#[utoipa::path(
    get,
    path = "/api/reservoir",
    tag = "reservoir",
    summary = "Barrel status",
    description = "Channel states, interlocks, runtime, the active fill, the last result, the fault and restart holds.",
    responses((status = 200, description = "Barrel status", body = ReservoirStatus))
)]
pub(super) fn get_reservoir() {}

#[utoipa::path(
    get,
    path = "/api/reservoir/settings",
    tag = "reservoir",
    summary = "Barrel settings",
    responses((status = 200, description = "Stored settings", body = ReservoirSettings))
)]
pub(super) fn get_reservoir_settings() {}

#[utoipa::path(
    patch,
    path = "/api/reservoir/settings",
    tag = "reservoir",
    summary = "Update the barrel settings",
    description = "Partial update stored in NVS. Set `target_tds_ppm` to `null` to fill with RO only.",
    request_body = ReservoirSettingsPatch,
    responses(
        (status = 200, description = "Stored settings", body = ReservoirSettings),
        (status = 400, description = "A value the device rejects", content_type = "text/plain", body = String),
        (status = 503, description = "The settings could not be written to NVS", content_type = "text/plain", body = String)
    )
)]
pub(super) fn patch_reservoir_settings() {}

#[utoipa::path(
    put,
    path = "/api/reservoir/{target}/override",
    tag = "reservoir",
    summary = "Override a barrel output",
    description = include_str!("reservoir-override.md"),
    params(("target" = OverrideTarget, Path, description = "Output; `ro` drives the RO valve and the booster together")),
    request_body = SetReservoirOverrideRequest,
    responses(
        (status = 200, description = "Barrel status", body = ReservoirStatus),
        (status = 400, description = "A missing or out-of-range duration", content_type = "text/plain", body = String),
        (status = 409, description = "A barrel fill is running", content_type = "text/plain", body = String),
        (status = 423, description = "Blocked; the body names the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_reservoir_override() {}

#[utoipa::path(
    delete,
    path = "/api/reservoir/{target}/override",
    tag = "reservoir",
    summary = "Clear a barrel override",
    params(("target" = OverrideTarget, Path, description = "Output")),
    responses((status = 204, description = "Override cleared"))
)]
pub(super) fn clear_reservoir_override() {}

#[utoipa::path(
    post,
    path = "/api/reservoir/{channel}/runtime/reset",
    tag = "reservoir",
    summary = "Zero a barrel runtime counter",
    params(("channel" = ReservoirChannel, Path, description = "Channel")),
    responses((status = 204, description = "Counter zeroed"))
)]
pub(super) fn reset_reservoir_runtime() {}

#[utoipa::path(
    post,
    path = "/api/reservoir/fill",
    tag = "reservoir",
    summary = "Start a manual fill",
    description = include_str!("reservoir-fill.md"),
    responses(
        (status = 202, description = "Accepted"),
        (status = 409, description = "A fill is already running", content_type = "text/plain", body = String),
        (status = 423, description = "Blocked; the body names the reason", content_type = "text/plain", body = String),
        (status = 503, description = "The fill could not be recorded", content_type = "text/plain", body = String)
    )
)]
pub(super) fn start_fill() {}

#[utoipa::path(
    delete,
    path = "/api/reservoir/fill",
    tag = "reservoir",
    summary = "Cancel the fill",
    responses(
        (status = 204, description = "Cancelled, also when no fill was running"),
        (status = 503, description = "Cancelled, but not recorded; the controller keeps retrying", content_type = "text/plain", body = String)
    )
)]
pub(super) fn cancel_fill() {}

#[utoipa::path(
    delete,
    path = "/api/reservoir/fault",
    tag = "reservoir",
    summary = "Clear the fill fault",
    description = "Clears the persistent fill lockout. Inspect the cause before clearing it.",
    responses(
        (status = 204, description = "Cleared, also when already clear"),
        (status = 423, description = "`the leak sensor is wet`", content_type = "text/plain", body = String),
        (status = 503, description = "`the fault could not be cleared in storage`", content_type = "text/plain", body = String)
    )
)]
pub(super) fn clear_reservoir_fault() {}
