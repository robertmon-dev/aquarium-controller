use picoserve::extract::State;
use picoserve::response::{Json, StatusCode};
use serde::Deserialize;

use crate::adapters::inbound::http::routes::DebugState;
use crate::adapters::inbound::http::signed_json::SignedJson;
use crate::domain::debug::{DebugOutput, DebugStateDto, FULL_LEVEL};
use crate::domain::heater::HeaterId;
use crate::domain::lighting::RgbwChannel;
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;
use crate::ports::inbound::{DebugControl, DebugError};

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct DebugSwitchRequest {
    pub on: bool,

    #[serde(default)]
    pub duration_s: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct DebugDutyRequest {
    pub duty_percent: u8,

    #[serde(default)]
    pub duration_s: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct DebugInterlocksRequest {
    pub enabled: bool,
}

type Reply = Result<Json<DebugStateDto>, (StatusCode, &'static str)>;

fn reply(result: Result<DebugStateDto, DebugError>, route: &'static str) -> Reply {
    match result {
        Ok(state) => {
            tracing::info!(route, "debug change applied");
            Ok(Json(state))
        }
        Err(DebugError::Invalid(reason)) => {
            tracing::warn!(route, reason, "debug change rejected");
            Err((StatusCode::BAD_REQUEST, reason))
        }
        Err(DebugError::Blocked(blocker)) => {
            tracing::warn!(route, reason = blocker.name(), "debug change blocked");
            Err((StatusCode::CONFLICT, blocker.name()))
        }
        Err(DebugError::Hardware(reason)) => {
            tracing::error!(route, reason, "debug output failed");
            Err((StatusCode::INTERNAL_SERVER_ERROR, reason))
        }
    }
}

const fn level(on: bool) -> u8 {
    if on {
        FULL_LEVEL
    } else {
        0
    }
}

fn switch<D: DebugControl>(
    debug: &D,
    output: DebugOutput,
    request: DebugSwitchRequest,
    route: &'static str,
) -> Reply {
    reply(
        debug.set(output, level(request.on), request.duration_s),
        route,
    )
}

pub async fn state<D: DebugControl>(
    State(DebugState(debug)): State<DebugState<D>>,
) -> Json<DebugStateDto> {
    tracing::info!("GET /api/debug");

    Json(debug.state())
}

pub async fn set_pump<D: DebugControl>(
    id: PumpId,
    State(DebugState(debug)): State<DebugState<D>>,
    SignedJson(request): SignedJson<DebugSwitchRequest>,
) -> Reply {
    switch(
        &*debug,
        DebugOutput::Pump(id),
        request,
        "PUT /api/debug/pumps/{id}",
    )
}

pub async fn set_reservoir<D: DebugControl>(
    channel: ReservoirChannel,
    State(DebugState(debug)): State<DebugState<D>>,
    SignedJson(request): SignedJson<DebugSwitchRequest>,
) -> Reply {
    switch(
        &*debug,
        DebugOutput::Reservoir(channel),
        request,
        "PUT /api/debug/reservoir/{channel}",
    )
}

pub async fn set_heater<D: DebugControl>(
    id: HeaterId,
    State(DebugState(debug)): State<DebugState<D>>,
    SignedJson(request): SignedJson<DebugSwitchRequest>,
) -> Reply {
    switch(
        &*debug,
        DebugOutput::Heater(id),
        request,
        "PUT /api/debug/heaters/{id}",
    )
}

pub async fn set_rgbw<D: DebugControl>(
    channel: RgbwChannel,
    State(DebugState(debug)): State<DebugState<D>>,
    SignedJson(request): SignedJson<DebugDutyRequest>,
) -> Reply {
    reply(
        debug.set(
            DebugOutput::Rgbw(channel),
            request.duty_percent,
            request.duration_s,
        ),
        "PUT /api/debug/rgbw/{channel}",
    )
}

pub async fn set_sump_light<D: DebugControl>(
    State(DebugState(debug)): State<DebugState<D>>,
    SignedJson(request): SignedJson<DebugSwitchRequest>,
) -> Reply {
    switch(
        &*debug,
        DebugOutput::SumpLight,
        request,
        "PUT /api/debug/sump-light",
    )
}

pub async fn set_co2<D: DebugControl>(
    State(DebugState(debug)): State<DebugState<D>>,
    SignedJson(request): SignedJson<DebugSwitchRequest>,
) -> Reply {
    switch(&*debug, DebugOutput::Co2, request, "PUT /api/debug/co2")
}

pub async fn all_off<D: DebugControl>(State(DebugState(debug)): State<DebugState<D>>) -> Reply {
    reply(debug.all_off(), "POST /api/debug/all-off")
}

pub async fn set_interlocks<D: DebugControl>(
    State(DebugState(debug)): State<DebugState<D>>,
    SignedJson(request): SignedJson<DebugInterlocksRequest>,
) -> Json<DebugStateDto> {
    tracing::warn!(enabled = request.enabled, "PUT /api/debug/interlocks");

    Json(debug.set_interlocks(request.enabled))
}
