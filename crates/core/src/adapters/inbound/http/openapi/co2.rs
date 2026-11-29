use crate::domain::co2::{
    Co2Reason, Co2Settings, Co2SettingsPatch, Co2StatusDto, SetCo2LockRequest,
    SetCo2OverrideRequest,
};

#[utoipa::path(
    get,
    path = "/api/co2",
    tag = "co2",
    summary = "CO2 valve status",
    description = "`open`, `reason` (the rule keeping the valve closed, `null` while it is open), `mode`, `override_expires_in_s`, `manual_lock`, `ph_latch`, today's `window` and `fault`.",
    responses((status = 200, description = "Valve status", body = Co2StatusDto))
)]
pub(super) fn get_co2() {}

#[utoipa::path(
    get,
    path = "/api/co2/settings",
    tag = "co2",
    summary = "CO2 settings",
    description = "`open_before_sunrise_min`, `close_before_sunset_min`, `ph_floor` and `ph_trip_s`.",
    responses((status = 200, description = "Stored settings", body = Co2Settings))
)]
pub(super) fn get_co2_settings() {}

#[utoipa::path(
    patch,
    path = "/api/co2/settings",
    tag = "co2",
    summary = "Update the CO2 settings",
    description = "Partial update, merged and validated as a whole.",
    request_body = Co2SettingsPatch,
    responses(
        (status = 200, description = "Stored settings", body = Co2Settings),
        (status = 400, description = "A value the device rejects", content_type = "text/plain", body = String),
        (status = 500, description = "The settings could not be written to NVS", content_type = "text/plain", body = String)
    )
)]
pub(super) fn patch_co2_settings() {}

#[utoipa::path(
    put,
    path = "/api/co2/override",
    tag = "co2",
    summary = "Force the valve open or closed",
    description = "`{\"state\":\"on\"|\"off\",\"duration_s\":…}` with 1-14400 s. Switching on is refused while a safety rule keeps the valve closed.",
    request_body = SetCo2OverrideRequest,
    responses(
        (status = 200, description = "Valve status", body = Co2StatusDto),
        (status = 400, description = "A missing or out-of-range duration", content_type = "text/plain", body = String),
        (status = 409, description = "`on` is blocked; the body is the blocking reason", content_type = "text/plain", body = Co2Reason)
    )
)]
pub(super) fn set_co2_override() {}

#[utoipa::path(
    delete,
    path = "/api/co2/override",
    tag = "co2",
    summary = "Clear the valve override",
    responses((status = 204, description = "Back to the daily cycle"))
)]
pub(super) fn clear_co2_override() {}

#[utoipa::path(
    put,
    path = "/api/co2/lock",
    tag = "co2",
    summary = "Set the manual lock",
    description = "`{\"locked\":true}` keeps the valve closed until unlocked. The lock is stored in NVS and survives a restart. A lock takes effect at once, even when the NVS write fails; an unlock takes effect only once it is stored.",
    request_body = SetCo2LockRequest,
    responses(
        (status = 200, description = "Valve status", body = Co2StatusDto),
        (status = 500, description = "The change could not be written to NVS, or a lockout record that could not be read at boot still cannot be read back. A lock still holds in RAM and the loop retries the write; an unlock leaves the lock on", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_co2_lock() {}

#[utoipa::path(
    delete,
    path = "/api/co2/ph-latch",
    tag = "co2",
    summary = "Clear the pH latch",
    responses(
        (status = 200, description = "Valve status", body = Co2StatusDto),
        (status = 409, description = "`ph_low` while pH is still below the floor, `ph_unavailable` without a reading", content_type = "text/plain", body = Co2Reason),
        (status = 500, description = "The change could not be written to NVS, or a lockout record that could not be read at boot still cannot be read back", content_type = "text/plain", body = String)
    )
)]
pub(super) fn clear_co2_ph_latch() {}
