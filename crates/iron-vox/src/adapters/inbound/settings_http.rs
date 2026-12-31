use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::{routing::get, Json, Router};

use crate::dto::{Availability, NotificationPreferenceDto, NotificationPreferenceViewDto};
use crate::ports::Preferences;

struct Api<P> {
    preferences: P,
    available: Availability,
}

pub fn router<P: Preferences + Send + Sync + 'static>(
    preferences: P,
    available: Availability,
) -> Router {
    Router::new()
        .route(
            "/iron-vox/settings/notifications",
            get(read::<P>).patch(update::<P>),
        )
        .with_state(Arc::new(Api {
            preferences,
            available,
        }))
}

async fn read<P: Preferences>(
    State(api): State<Arc<Api<P>>>,
) -> Result<Json<Vec<NotificationPreferenceViewDto>>, StatusCode> {
    let rows = api.preferences.load().await.map_err(storage_error)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| NotificationPreferenceViewDto {
                available: api.available.has(row.channel),
                kind: row.kind,
                channel: row.channel,
                enabled: row.enabled,
            })
            .collect(),
    ))
}

async fn update<P: Preferences>(
    State(api): State<Arc<Api<P>>>,
    Json(change): Json<NotificationPreferenceDto>,
) -> Result<Json<NotificationPreferenceDto>, StatusCode> {
    api.preferences
        .set(change.kind, change.channel, change.enabled)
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
