use crate::adapters::inbound::http::handlers::lighting::SetOverrideRequest;
use crate::adapters::inbound::http::handlers::sump_light::SetSumpLightRequest;
use crate::domain::lighting::{LightingOverride, LightingPalette, LightingPalettePatch};
use crate::domain::metrics::LightingScheduleDto;
use crate::domain::sump_light::SumpLightStatus;

#[utoipa::path(
    get,
    path = "/api/lighting/override",
    tag = "lighting",
    summary = "Current lighting override",
    responses(
        (status = 200, description = "The active override", body = LightingOverride),
        (status = 204, description = "No override is active")
    )
)]
pub(super) fn get_lighting_override() {}

#[utoipa::path(
    put,
    path = "/api/lighting/override",
    tag = "lighting",
    summary = "Override the lighting",
    description = "Show a profile (`off`, `sunrise`, `daylight`, `sunset`, `moonlight`) or explicit RGBW percentages, optionally for `duration_s` seconds. The override reaches the outputs and telemetry immediately.",
    request_body = SetOverrideRequest,
    responses(
        (status = 200, description = "The override now active", body = LightingOverride),
        (status = 400, description = "An invalid target or a zero duration", content_type = "text/plain", body = String),
        (status = 503, description = "Lighting control is not running", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_lighting_override() {}

#[utoipa::path(
    delete,
    path = "/api/lighting/override",
    tag = "lighting",
    summary = "Clear the lighting override",
    responses((status = 204, description = "Back to the schedule"))
)]
pub(super) fn clear_lighting_override() {}

#[utoipa::path(
    get,
    path = "/api/lighting/palette",
    tag = "lighting",
    summary = "Stored lighting palette",
    description = "Sunrise, daylight, sunset and moonlight colours as RGBW percentages.",
    responses((status = 200, description = "Stored palette", body = LightingPalette))
)]
pub(super) fn get_lighting_palette() {}

#[utoipa::path(
    patch,
    path = "/api/lighting/palette",
    tag = "lighting",
    summary = "Update the lighting palette",
    description = "Partial update, merged and validated as a whole; each colour present carries all four channels.",
    request_body = LightingPalettePatch,
    responses(
        (status = 200, description = "Stored palette", body = LightingPalette),
        (status = 400, description = "A channel above 100", content_type = "text/plain", body = String),
        (status = 500, description = "The palette could not be written to NVS", content_type = "text/plain", body = String)
    )
)]
pub(super) fn patch_lighting_palette() {}

#[utoipa::path(
    get,
    path = "/api/lighting/schedule/{month}",
    tag = "lighting",
    summary = "Lighting schedule preview",
    description = "One day of the month's schedule in 5-minute steps, one array per RGBW channel, computed from the stored palette.",
    params(("month" = u8, Path, description = "Month, 1-12", minimum = 1, maximum = 12, example = 6)),
    responses(
        (status = 200, description = "Schedule preview", body = LightingScheduleDto),
        (status = 400, description = "Month outside 1-12", content_type = "text/plain", body = String)
    )
)]
pub(super) fn get_lighting_schedule() {}

#[utoipa::path(
    get,
    path = "/api/sump-light",
    tag = "lighting",
    summary = "Sump light state",
    description = "`on` is the output as driven, `expires_in_s` is reported only while the light is on.",
    responses((status = 200, description = "Sump light state", body = SumpLightStatus))
)]
pub(super) fn get_sump_light() {}

#[utoipa::path(
    put,
    path = "/api/sump-light",
    tag = "lighting",
    summary = "Switch the sump light",
    description = "`{\"on\":true}`, `{\"on\":true,\"duration_s\":1800}` (60-86400 s) or `{\"on\":false}`. The response shows the output as driven right now, so straight after a request it can still show the previous value, with `expires_in_s` null until the light is on: the loop switches the output a moment later and republishes telemetry. The state lives in RAM: the light is off after a restart.",
    request_body = SetSumpLightRequest,
    responses(
        (status = 200, description = "Sump light state", body = SumpLightStatus),
        (status = 400, description = "A duration outside 60-86400 s", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_sump_light() {}
