use picoserve::extract::State;
use picoserve::response::{Json, NoContent, StatusCode};

use crate::adapters::inbound::http::routes::Co2State;
use crate::adapters::inbound::http::signed_json::SignedJson;
use crate::domain::co2::{
    Co2Settings, Co2SettingsPatch, Co2StatusDto, SetCo2LockRequest, SetCo2OverrideRequest,
};
use crate::ports::inbound::{Co2Control, Co2LatchError, Co2OverrideError, Co2SettingsError};

type Rejection = (StatusCode, &'static str);

pub async fn status<G: Co2Control>(State(Co2State(co2)): State<Co2State<G>>) -> Json<Co2StatusDto> {
    tracing::info!("GET /api/co2");

    Json(co2.status())
}

pub async fn settings<G: Co2Control>(
    State(Co2State(co2)): State<Co2State<G>>,
) -> Json<Co2Settings> {
    tracing::info!("GET /api/co2/settings");

    Json(co2.settings())
}

pub async fn patch_settings<G: Co2Control>(
    State(Co2State(co2)): State<Co2State<G>>,
    SignedJson(patch): SignedJson<Co2SettingsPatch>,
) -> Result<Json<Co2Settings>, Rejection> {
    match co2.apply_settings(patch) {
        Ok(updated) => {
            tracing::info!("PATCH /api/co2/settings");
            Ok(Json(updated))
        }
        Err(Co2SettingsError::Invalid(reason)) => {
            tracing::warn!(reason, "PATCH /api/co2/settings rejected");
            Err((StatusCode::BAD_REQUEST, reason))
        }
        Err(Co2SettingsError::NotPersisted(reason)) => {
            tracing::error!(reason, "PATCH /api/co2/settings was not stored");
            Err((StatusCode::INTERNAL_SERVER_ERROR, reason))
        }
    }
}

pub async fn set_override<G: Co2Control>(
    State(Co2State(co2)): State<Co2State<G>>,
    SignedJson(request): SignedJson<SetCo2OverrideRequest>,
) -> Result<Json<Co2StatusDto>, Rejection> {
    match co2.set_override(request.state, request.duration_s) {
        Ok(status) => {
            tracing::info!(state = ?request.state, duration_s = request.duration_s, "PUT /api/co2/override");
            Ok(Json(status))
        }
        Err(Co2OverrideError::Invalid(reason)) => {
            tracing::warn!(reason, "PUT /api/co2/override rejected");
            Err((StatusCode::BAD_REQUEST, reason))
        }
        Err(Co2OverrideError::Blocked(reason)) => {
            tracing::warn!(reason = reason.name(), "PUT /api/co2/override blocked");
            Err((StatusCode::CONFLICT, reason.name()))
        }
    }
}

pub async fn clear_override<G: Co2Control>(
    State(Co2State(co2)): State<Co2State<G>>,
) -> (StatusCode, NoContent) {
    tracing::info!("DELETE /api/co2/override");
    co2.clear_override();
    (StatusCode::NO_CONTENT, NoContent)
}

pub async fn set_lock<G: Co2Control>(
    State(Co2State(co2)): State<Co2State<G>>,
    SignedJson(request): SignedJson<SetCo2LockRequest>,
) -> Result<Json<Co2StatusDto>, Rejection> {
    match co2.set_lock(request.locked) {
        Ok(status) => {
            tracing::info!(locked = request.locked, "PUT /api/co2/lock");
            Ok(Json(status))
        }
        Err(reason) => {
            tracing::error!(reason, "PUT /api/co2/lock was not stored");
            Err((StatusCode::INTERNAL_SERVER_ERROR, reason))
        }
    }
}

pub async fn clear_ph_latch<G: Co2Control>(
    State(Co2State(co2)): State<Co2State<G>>,
) -> Result<Json<Co2StatusDto>, Rejection> {
    match co2.clear_ph_latch() {
        Ok(status) => {
            tracing::info!("DELETE /api/co2/ph-latch");
            Ok(Json(status))
        }
        Err(Co2LatchError::Blocked(reason)) => {
            tracing::warn!(reason = reason.name(), "DELETE /api/co2/ph-latch blocked");
            Err((StatusCode::CONFLICT, reason.name()))
        }
        Err(Co2LatchError::NotPersisted(reason)) => {
            tracing::error!(reason, "DELETE /api/co2/ph-latch was not stored");
            Err((StatusCode::INTERNAL_SERVER_ERROR, reason))
        }
    }
}
