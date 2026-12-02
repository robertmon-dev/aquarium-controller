use std::sync::Arc;

use axum::extract::State;
use axum::http::{header::AUTHORIZATION, HeaderMap, StatusCode};
use axum::{routing::get, Json, Router};
use subtle::ConstantTimeEq;

use crate::domain::Notice;
use crate::dto::{NotificationChannel, NotificationPreferenceDto};
use crate::ports::Preferences;

struct Api<P> {
    preferences: P,
    token: String,
}

pub fn router<P: Preferences + Send + Sync + 'static>(preferences: P, token: String) -> Router {
    Router::new()
        .route(
            "/iron-vox/settings/notifications",
            get(read::<P>).patch(update::<P>),
        )
        .with_state(Arc::new(Api { preferences, token }))
}

async fn read<P: Preferences>(
    State(api): State<Arc<Api<P>>>,
) -> Result<Json<Vec<NotificationPreferenceDto>>, StatusCode> {
    let settings = api.preferences.load().await.map_err(storage_error)?;
    Ok(Json(
        [Notice::TelemetryMissing, Notice::TelemetryRestored]
            .into_iter()
            .map(|kind| NotificationPreferenceDto {
                kind,
                channel: NotificationChannel::Email,
                enabled: settings.enabled(kind),
            })
            .collect(),
    ))
}

async fn update<P: Preferences>(
    State(api): State<Arc<Api<P>>>,
    headers: HeaderMap,
    Json(change): Json<NotificationPreferenceDto>,
) -> Result<Json<NotificationPreferenceDto>, StatusCode> {
    if api.token.is_empty() {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let presented = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.as_bytes().strip_prefix(b"Bearer "))
        .unwrap_or_default();
    if !bool::from(presented.ct_eq(api.token.as_bytes())) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    api.preferences
        .set(change.kind, change.enabled)
        .await
        .map_err(storage_error)?;
    Ok(Json(change))
}

fn storage_error(error: anyhow::Error) -> StatusCode {
    eprintln!("Iron Vox notification settings: {error:#}");
    StatusCode::SERVICE_UNAVAILABLE
}

#[cfg(test)]
mod tests;
