use crate::adapters::inbound::http::handlers::debug::{
    DebugDutyRequest, DebugInterlocksRequest, DebugSwitchRequest,
};
use crate::domain::debug::{DebugBlocker, DebugStateDto};
use crate::domain::heater::HeaterId;
use crate::domain::lighting::RgbwChannel;
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;

#[utoipa::path(
    get,
    path = "/api/debug",
    tag = "debug",
    summary = "Debug outputs and interlocks",
    description = "Only in firmware built in Debug mode. Every output in a fixed order (`pumps`, `reservoir`, `heaters`, `rgbw`, `sump_light`, `co2`) with `on`, `duty_percent` (RGBW only), `remaining_s` and `fault`, and the outputs the interlocks currently block, including ones that are off.",
    responses((status = 200, description = "Debug state", body = DebugStateDto))
)]
pub(super) fn get_debug() {}

#[utoipa::path(
    put,
    path = "/api/debug/pumps/{id}",
    tag = "debug",
    summary = "Switch a pump relay",
    description = "Only in firmware built in Debug mode. `duration_s` of 1 up to the output limit; without it the output limit applies. Switching off is never blocked.",
    params(("id" = PumpId, Path, description = "Pump")),
    request_body = DebugSwitchRequest,
    responses(
        (status = 200, description = "Debug state", body = DebugStateDto),
        (status = 400, description = "A zero or over-limit duration", content_type = "text/plain", body = String),
        (status = 409, description = "An interlock blocks switching on; the body is the blocker", content_type = "text/plain", body = DebugBlocker),
        (status = 500, description = "The relay could not be set; the body is the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_debug_pump() {}

#[utoipa::path(
    put,
    path = "/api/debug/reservoir/{channel}",
    tag = "debug",
    summary = "Switch a reservoir relay",
    description = "Only in firmware built in Debug mode. `duration_s` of 1 up to the output limit; without it the output limit applies. Switching off is never blocked.",
    params(("channel" = ReservoirChannel, Path, description = "Reservoir channel")),
    request_body = DebugSwitchRequest,
    responses(
        (status = 200, description = "Debug state", body = DebugStateDto),
        (status = 400, description = "A zero or over-limit duration", content_type = "text/plain", body = String),
        (status = 409, description = "An interlock blocks switching on; the body is the blocker", content_type = "text/plain", body = DebugBlocker),
        (status = 500, description = "The relay could not be set; the body is the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_debug_reservoir() {}

#[utoipa::path(
    put,
    path = "/api/debug/heaters/{id}",
    tag = "debug",
    summary = "Switch a heater SSR",
    description = "Only in firmware built in Debug mode. `duration_s` of 1 up to the heater limit; without it the heater limit applies. Switching off is never blocked.",
    params(("id" = HeaterId, Path, description = "Heater")),
    request_body = DebugSwitchRequest,
    responses(
        (status = 200, description = "Debug state", body = DebugStateDto),
        (status = 400, description = "A zero or over-limit duration", content_type = "text/plain", body = String),
        (status = 409, description = "An interlock blocks switching on; the body is the blocker", content_type = "text/plain", body = DebugBlocker),
        (status = 500, description = "The SSR could not be set; the body is the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_debug_heater() {}

#[utoipa::path(
    put,
    path = "/api/debug/rgbw/{channel}",
    tag = "debug",
    summary = "Set an RGBW channel duty",
    description = "Only in firmware built in Debug mode. `duty_percent` of 0-100, where 0 switches the channel off. `duration_s` of 1 up to the output limit; without it the output limit applies. Lights are never blocked.",
    params(("channel" = RgbwChannel, Path, description = "RGBW channel")),
    request_body = DebugDutyRequest,
    responses(
        (status = 200, description = "Debug state", body = DebugStateDto),
        (status = 400, description = "A duty over 100 or a zero or over-limit duration", content_type = "text/plain", body = String),
        (status = 500, description = "The PWM channel could not be set; the body is the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_debug_rgbw() {}

#[utoipa::path(
    put,
    path = "/api/debug/sump-light",
    tag = "debug",
    summary = "Switch the sump light",
    description = "Only in firmware built in Debug mode. `duration_s` of 1 up to the output limit; without it the output limit applies. Lights are never blocked.",
    request_body = DebugSwitchRequest,
    responses(
        (status = 200, description = "Debug state", body = DebugStateDto),
        (status = 400, description = "A zero or over-limit duration", content_type = "text/plain", body = String),
        (status = 500, description = "The light could not be set; the body is the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_debug_sump_light() {}

#[utoipa::path(
    put,
    path = "/api/debug/co2",
    tag = "debug",
    summary = "Switch the CO2 valve",
    description = "Only in firmware built in Debug mode. `duration_s` of 1 up to the output limit; without it the output limit applies. Opening needs a fresh pH reading at or above the stored floor and the return pump running. Closing is never blocked.",
    request_body = DebugSwitchRequest,
    responses(
        (status = 200, description = "Debug state", body = DebugStateDto),
        (status = 400, description = "A zero or over-limit duration", content_type = "text/plain", body = String),
        (status = 409, description = "An interlock blocks opening; the body is the blocker", content_type = "text/plain", body = DebugBlocker),
        (status = 500, description = "The valve could not be set; the body is the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn set_debug_co2() {}

#[utoipa::path(
    post,
    path = "/api/debug/all-off",
    tag = "debug",
    summary = "Switch every output off",
    description = "Only in firmware built in Debug mode. Tries every output, even after one fails.",
    responses(
        (status = 200, description = "Debug state", body = DebugStateDto),
        (status = 500, description = "An output could not be switched off; the body is the reason", content_type = "text/plain", body = String)
    )
)]
pub(super) fn debug_all_off() {}

#[utoipa::path(
    put,
    path = "/api/debug/interlocks",
    tag = "debug",
    summary = "Enable or disable the interlocks",
    description = "Only in firmware built in Debug mode. Disabled interlocks stay disabled until a restart; enabling them again switches off every output they block. Hardware cut-offs always work.",
    request_body = DebugInterlocksRequest,
    responses((status = 200, description = "Debug state", body = DebugStateDto))
)]
pub(super) fn set_debug_interlocks() {}
