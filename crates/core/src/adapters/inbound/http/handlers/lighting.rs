use picoserve::extract::State;
use picoserve::response::{Json, NoContent, StatusCode};
use serde::Deserialize;

use crate::adapters::inbound::http::routes::LightingState;
use crate::adapters::inbound::http::signed_json::SignedJson;
use crate::domain::lighting::{
    LightingOverride, LightingPalette, LightingPalettePatch, LightingSchedule, LightingTarget,
};
use crate::domain::metrics::LightingScheduleDto;
use crate::ports::inbound::{LightingControl, LightingPaletteError};

const PREVIEW_STEP_MINUTES: u16 = 5;

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct SetOverrideRequest {
    pub target: LightingTarget,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub duration_s: Option<u32>,
}

impl SetOverrideRequest {
    fn validate(&self) -> Result<(), &'static str> {
        self.target.validate()?;

        if self.duration_s == Some(0) {
            return Err("duration must be positive");
        }

        Ok(())
    }
}

pub async fn current<L: LightingControl>(
    State(LightingState(lighting)): State<LightingState<L>>,
) -> Result<Json<LightingOverride>, (StatusCode, NoContent)> {
    tracing::info!("GET /api/lighting/override");

    match lighting.current_override() {
        Some(over) => Ok(Json(over)),
        None => Err((StatusCode::NO_CONTENT, NoContent)),
    }
}

pub async fn set<L: LightingControl>(
    State(LightingState(lighting)): State<LightingState<L>>,
    SignedJson(request): SignedJson<SetOverrideRequest>,
) -> Result<Json<LightingOverride>, (StatusCode, &'static str)> {
    if let Err(reason) = request.validate() {
        tracing::warn!(reason, "PUT /api/lighting/override rejected");
        return Err((StatusCode::BAD_REQUEST, reason));
    }

    if lighting
        .set_override(request.target, request.duration_s)
        .is_err()
    {
        tracing::warn!("PUT /api/lighting/override refused, lighting control is not running");
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "lighting control is not running",
        ));
    }
    tracing::info!(?request.target, "PUT /api/lighting/override");

    Ok(Json(lighting.current_override().expect(
        "override was just set and duration_s > 0 is enforced",
    )))
}

pub async fn clear<L: LightingControl>(
    State(LightingState(lighting)): State<LightingState<L>>,
) -> (StatusCode, NoContent) {
    tracing::info!("DELETE /api/lighting/override");
    lighting.clear_override();
    (StatusCode::NO_CONTENT, NoContent)
}

pub async fn schedule<L: LightingControl>(
    month: u8,
    State(LightingState(lighting)): State<LightingState<L>>,
) -> Result<Json<LightingScheduleDto>, (StatusCode, &'static str)> {
    tracing::info!(month, "GET /api/lighting/schedule");

    LightingSchedule::new()
        .try_preview(month, PREVIEW_STEP_MINUTES, &lighting.palette())
        .map(Json)
        .ok_or((StatusCode::BAD_REQUEST, "month must be 1-12\n"))
}

pub async fn palette<L: LightingControl>(
    State(LightingState(lighting)): State<LightingState<L>>,
) -> Json<LightingPalette> {
    tracing::info!("GET /api/lighting/palette");

    Json(lighting.palette())
}

pub async fn patch_palette<L: LightingControl>(
    State(LightingState(lighting)): State<LightingState<L>>,
    SignedJson(patch): SignedJson<LightingPalettePatch>,
) -> Result<Json<LightingPalette>, (StatusCode, &'static str)> {
    match lighting.apply_palette(patch) {
        Ok(updated) => {
            tracing::info!("PATCH /api/lighting/palette");
            Ok(Json(updated))
        }
        Err(LightingPaletteError::Invalid(reason)) => {
            tracing::warn!(reason, "PATCH /api/lighting/palette rejected");
            Err((StatusCode::BAD_REQUEST, reason))
        }
        Err(LightingPaletteError::NotPersisted(reason)) => {
            tracing::error!(reason, "PATCH /api/lighting/palette was not stored");
            Err((StatusCode::INTERNAL_SERVER_ERROR, reason))
        }
    }
}
