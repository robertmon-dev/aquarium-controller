use crate::adapters::inbound::http::handlers::heaters::SetHeaterOverrideRequest;
use crate::domain::heater::{
    HeaterId, HeaterSettings, HeaterSettingsPatch, HeaterStatus, HeatersStatus,
};

#[utoipa::path(
    get,
    path = "/api/heaters",
    tag = "heaters",
    summary = "Heater status",
    description = "Both heaters (`tank`, `sump`): output, mode, fault, override expiry and target.",
    responses((status = 200, description = "Heater status", body = HeatersStatus))
)]
pub(super) fn get_heaters() {}

#[utoipa::path(
    get,
    path = "/api/heaters/settings",
    tag = "heaters",
    summary = "Thermostat settings",
    description = "Per-heater target and hysteresis, and the shared cutoff.",
    responses((status = 200, description = "Stored settings", body = HeaterSettings))
)]
pub(super) fn get_heater_settings() {}

#[utoipa::path(
    patch,
    path = "/api/heaters/settings",
    tag = "heaters",
    summary = "Update the thermostat settings",
    description = "Partial update, merged and validated as a whole. A zone's `target_celsius` and `hysteresis_celsius` travel together. Limits: targets 15-32 °C, hysteresis 0.1-2.0 °C, a cutoff of at most 35 °C above both targets.",
    request_body = HeaterSettingsPatch,
    responses(
        (status = 200, description = "Stored settings", body = HeaterSettings),
        (status = 400, description = "A value the device rejects", content_type = "text/plain", body = String),
        (status = 500, description = "The settings could not be written to NVS", content_type = "text/plain", body = String)
    )
)]
pub(super) fn patch_heater_settings() {}

#[utoipa::path(
    put,
    path = "/api/heaters/{id}/override",
    tag = "heaters",
    summary = "Force a heater on or off",
    description = "`on` needs `duration_s` of 1-3600; `off` without one lasts until cleared. A manual `on` is subject to the same safeguards. The heater stays off if its own temperature is unavailable or either zone reports a temperature at or above the cutoff. Status reports the reason. Overrides live in RAM.",
    params(("id" = HeaterId, Path, description = "Heater")),
    request_body = SetHeaterOverrideRequest,
    responses(
        (status = 200, description = "Heater status", body = HeaterStatus),
        (status = 400, description = "A missing or out-of-range duration", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_heater_override() {}

#[utoipa::path(
    delete,
    path = "/api/heaters/{id}/override",
    tag = "heaters",
    summary = "Clear a heater override",
    params(("id" = HeaterId, Path, description = "Heater")),
    responses((status = 204, description = "Back to the thermostat"))
)]
pub(super) fn clear_heater_override() {}
