use picoserve::extract::State;
use picoserve::io::Read;
use picoserve::response::{Connection, IntoResponse, Json, NoContent, ResponseWriter, StatusCode};
use picoserve::ResponseSent;
use serde::{Deserialize, Serialize};

use crate::adapters::inbound::http::routes::PumpState;
use crate::adapters::inbound::http::signed_json::SignedJson;
use crate::domain::pump::{
    Blocker, ChannelStatus, OperationKind, PumpId, PumpSettings, PumpSettingsPatch, PumpsStatus,
    WaterChangePlan,
};
use crate::ports::inbound::{
    CancelError, FloodResetError, OverrideError, PumpControl, PumpSettingsError, StartError,
};

type Rejection = (StatusCode, &'static str);
type Empty = (StatusCode, NoContent);

const DRAIN_CONFIRMATION: &str = "drain_all";
const FILL_CONFIRMATION: &str = "fill_all";

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct StartFullDrainRequest {
    #[serde(default)]
    pub confirm: String,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct StartFullFillRequest {
    #[serde(default)]
    pub confirm: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(optional, as = "Option<bool>"))]
    pub force: bool,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct BlockedResponse {
    pub blocked_by: Blocker,
    pub reason: &'static str,
}

pub enum Refusal {
    Text(Rejection),
    Blocked(Blocker),
}

impl IntoResponse for Refusal {
    async fn write_to<R: Read, W: ResponseWriter<Error = R::Error>>(
        self,
        connection: Connection<'_, R>,
        response_writer: W,
    ) -> Result<ResponseSent, W::Error> {
        match self {
            Self::Text(rejection) => rejection.write_to(connection, response_writer).await,
            Self::Blocked(blocked_by) => {
                let body = BlockedResponse {
                    blocked_by,
                    reason: blocker_reason(blocked_by),
                };
                Json(body)
                    .into_response()
                    .with_status_code(StatusCode::LOCKED)
                    .write_to(connection, response_writer)
                    .await
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct SetPumpOverrideRequest {
    #[serde(default)]
    pub duration_s: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct StartTopOffRequest {
    pub duration_s: u32,
}

pub async fn status<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Json<PumpsStatus> {
    tracing::info!("GET /api/pumps");

    Json(pumps.status())
}

pub async fn reset_flood<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    pumps.reset_flood().map_err(|error| match error {
        FloodResetError::Wet => (StatusCode::LOCKED, "a flood probe is still wet"),
        FloodResetError::Unavailable => (StatusCode::LOCKED, "both flood probes must report dry"),
        FloodResetError::Storage(reason) => (StatusCode::SERVICE_UNAVAILABLE, reason),
    })?;
    Ok((StatusCode::NO_CONTENT, NoContent))
}

pub async fn settings<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Json<PumpSettings> {
    tracing::info!("GET /api/pumps/settings");

    Json(pumps.settings())
}

pub async fn patch_settings<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
    SignedJson(patch): SignedJson<PumpSettingsPatch>,
) -> Result<Json<PumpSettings>, Rejection> {
    match pumps.apply_settings(patch) {
        Ok(updated) => {
            tracing::info!("PATCH /api/pumps/settings");
            Ok(Json(updated))
        }
        Err(PumpSettingsError::Invalid(reason)) => {
            tracing::warn!(reason, "PATCH /api/pumps/settings rejected");
            Err((StatusCode::BAD_REQUEST, reason))
        }
        Err(PumpSettingsError::NotPersisted(reason)) => {
            tracing::error!(reason, "PATCH /api/pumps/settings was not stored");
            Err((StatusCode::INTERNAL_SERVER_ERROR, reason))
        }
    }
}

pub async fn set_override<P: PumpControl>(
    id: PumpId,
    State(PumpState(pumps)): State<PumpState<P>>,
    SignedJson(request): SignedJson<SetPumpOverrideRequest>,
) -> Result<Json<ChannelStatus>, Rejection> {
    tracing::info!(pump = id.name(), duration_s = ?request.duration_s, "PUT /api/pumps/{{id}}/override");

    pumps
        .set_override(id, request.duration_s)
        .map(Json)
        .map_err(|error| override_rejection(id, error))
}

pub async fn clear_override<P: PumpControl>(
    id: PumpId,
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    tracing::info!(pump = id.name(), "DELETE /api/pumps/{{id}}/override");

    pumps
        .clear_override(id)
        .map(|()| (StatusCode::NO_CONTENT, NoContent))
        .map_err(|error| override_rejection(id, error))
}

pub async fn reset_runtime<P: PumpControl>(
    id: PumpId,
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Empty {
    tracing::info!(pump = id.name(), "POST /api/pumps/{{id}}/runtime/reset");
    pumps.reset_runtime(id);
    (StatusCode::NO_CONTENT, NoContent)
}

pub async fn start_top_off<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
    SignedJson(request): SignedJson<StartTopOffRequest>,
) -> Result<Empty, Rejection> {
    accepted(
        "POST /api/pumps/top-off",
        pumps.start_top_off(request.duration_s),
    )
}

pub async fn resume_top_off<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    accepted(
        "POST /api/pumps/top-off/resume",
        pumps.resume(OperationKind::TopOff),
    )
}

pub async fn cancel_top_off<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    cancelled(
        "DELETE /api/pumps/top-off",
        pumps.cancel(OperationKind::TopOff),
    )
}

pub async fn start_water_change<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
    SignedJson(plan): SignedJson<WaterChangePlan>,
) -> Result<Empty, Rejection> {
    accepted("POST /api/water-change", pumps.start_water_change(plan))
}

pub async fn resume_water_change<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    accepted(
        "POST /api/water-change/resume",
        pumps.resume(OperationKind::WaterChange),
    )
}

pub async fn cancel_water_change<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    cancelled(
        "DELETE /api/water-change",
        pumps.cancel(OperationKind::WaterChange),
    )
}

pub async fn start_full_drain<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
    SignedJson(request): SignedJson<StartFullDrainRequest>,
) -> Result<Empty, Refusal> {
    confirmed(&request.confirm, DRAIN_CONFIRMATION)?;
    full_accepted("POST /api/full-drain", pumps.start_full_drain())
}

pub async fn resume_full_drain<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Refusal> {
    full_accepted(
        "POST /api/full-drain/resume",
        pumps.resume(OperationKind::FullDrain),
    )
}

pub async fn cancel_full_drain<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    cancelled(
        "DELETE /api/full-drain",
        pumps.cancel(OperationKind::FullDrain),
    )
}

pub async fn clear_drained<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    cancelled("DELETE /api/full-drain/state", pumps.clear_drained())
}

pub async fn start_full_fill<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
    SignedJson(request): SignedJson<StartFullFillRequest>,
) -> Result<Empty, Refusal> {
    confirmed(&request.confirm, FILL_CONFIRMATION)?;
    full_accepted("POST /api/full-fill", pumps.start_full_fill(request.force))
}

pub async fn resume_full_fill<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Refusal> {
    full_accepted(
        "POST /api/full-fill/resume",
        pumps.resume(OperationKind::FullFill),
    )
}

pub async fn cancel_full_fill<P: PumpControl>(
    State(PumpState(pumps)): State<PumpState<P>>,
) -> Result<Empty, Rejection> {
    cancelled(
        "DELETE /api/full-fill",
        pumps.cancel(OperationKind::FullFill),
    )
}

fn confirmed(given: &str, expected: &str) -> Result<(), Refusal> {
    if given == expected {
        Ok(())
    } else {
        tracing::warn!(expected, "refused without its confirmation");
        Err(Refusal::Text((
            StatusCode::BAD_REQUEST,
            "the confirm field is missing or wrong",
        )))
    }
}

fn full_accepted(route: &'static str, result: Result<(), StartError>) -> Result<Empty, Refusal> {
    match result {
        Err(StartError::Blocked(blocker)) => {
            tracing::warn!(route, ?blocker, "blocked");
            Err(Refusal::Blocked(blocker))
        }
        other => accepted(route, other).map_err(Refusal::Text),
    }
}

fn cancelled(route: &'static str, result: Result<(), CancelError>) -> Result<Empty, Rejection> {
    match result {
        Ok(()) => {
            tracing::info!(route, "cancelled");
            Ok((StatusCode::NO_CONTENT, NoContent))
        }
        Err(CancelError::NotPersisted(reason)) => {
            tracing::error!(route, reason, "cancelled, but not recorded");
            Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "cancelled, but not recorded; the controller keeps retrying",
            ))
        }
        Err(CancelError::Conflict) => {
            tracing::warn!(route, "refused while a pump operation is active");
            Err((StatusCode::CONFLICT, "a pump operation is active"))
        }
    }
}

fn override_rejection(id: PumpId, error: OverrideError) -> Rejection {
    match error {
        OverrideError::NotOverridable => {
            tracing::warn!(pump = id.name(), "override on a channel without overrides");
            (
                StatusCode::NOT_FOUND,
                "only the return pump and the UV lamp take overrides",
            )
        }
        OverrideError::Invalid(reason) => {
            tracing::warn!(pump = id.name(), reason, "override rejected");
            (StatusCode::BAD_REQUEST, reason)
        }
        OverrideError::NotPersisted(reason) => {
            tracing::error!(pump = id.name(), reason, "override not persisted");
            (StatusCode::INTERNAL_SERVER_ERROR, reason)
        }
        OverrideError::ControlStopped => {
            tracing::warn!(
                pump = id.name(),
                "override refused, pump control is not running"
            );
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "pump control is not running",
            )
        }
    }
}

fn accepted(route: &'static str, result: Result<(), StartError>) -> Result<Empty, Rejection> {
    match result {
        Ok(()) => {
            tracing::info!(route, "accepted");
            Ok((StatusCode::ACCEPTED, NoContent))
        }
        Err(StartError::Invalid(reason)) => {
            tracing::warn!(route, reason, "rejected");
            Err((StatusCode::BAD_REQUEST, reason))
        }
        Err(StartError::Conflict) => {
            tracing::warn!(route, "conflict");
            Err((
                StatusCode::CONFLICT,
                "another pump operation is running, or none is suspended",
            ))
        }
        Err(StartError::Blocked(blocker)) => {
            tracing::warn!(route, ?blocker, "blocked");
            Err((StatusCode::LOCKED, blocker_reason(blocker)))
        }
        Err(StartError::NotPersisted(reason)) => {
            tracing::error!(route, reason, "not recorded");
            Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "the operation could not be recorded",
            ))
        }
    }
}

const fn blocker_reason(blocker: Blocker) -> &'static str {
    match blocker {
        Blocker::Leak => "the flood alarm is active",
        Blocker::SumpLow => "the sump is low",
        Blocker::ReservoirEmpty => "the makeup reservoir is empty",
        Blocker::TankOverflow => "the tank overflow sensor is wet",
        Blocker::LevelsUnavailable => "water level readings are unavailable",
        Blocker::ReturnOff => "the return pump is off",
        Blocker::SumpFull => "the sump is full",
        Blocker::RecentWaterChange => "the previous water change was too recent",
        Blocker::ReservoirLow => "the makeup reservoir does not hold enough for a water change",
        Blocker::WaterChange => "a water change is running",
        Blocker::SumpHigh => "a sump flood sensor is wet",
        Blocker::Interlock => "the opposite water pump may still be running",
        Blocker::LevelsUnavailableAfterDrain => "water levels are unavailable right after a drain",
        Blocker::SupervisionUnavailable => "the controller watchdog is not supervising the pumps",
        Blocker::StorageUnavailable => "a stored pump record cannot be read",
        Blocker::FloatSumpMin => "the sump minimum float is tripped",
        Blocker::FloatSumpMax => "the sump maximum float is tripped",
        Blocker::FloatReservoirMin => "the reservoir minimum float is tripped",
        Blocker::FloatsUnavailable => "the float switches cannot be read",
        Blocker::SystemDrained => "the system is drained; refill it first",
    }
}
