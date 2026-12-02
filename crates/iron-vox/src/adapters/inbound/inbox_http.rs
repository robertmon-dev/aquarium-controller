use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;

use super::settings_http::authorize;
use crate::dto::inbox::{InboxDto, InboxEntryDto, ReadAllDto, StatusChangeDto};
use crate::ports::Inbox;

const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 200;

struct Api<I> {
    inbox: I,
    token: String,
}

#[derive(Deserialize)]
struct Page {
    limit: Option<i64>,
}

pub fn router<I: Inbox + Send + Sync + 'static>(inbox: I, token: String) -> Router {
    Router::new()
        .route("/iron-vox/notifications", get(list::<I>))
        .route("/iron-vox/notifications/read-all", post(read_all::<I>))
        .route("/iron-vox/notifications/{id}", patch(mark::<I>))
        .with_state(Arc::new(Api { inbox, token }))
}

async fn list<I: Inbox>(
    State(api): State<Arc<Api<I>>>,
    Query(page): Query<Page>,
) -> Result<Json<InboxDto>, StatusCode> {
    let limit = page.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    Ok(Json(api.inbox.list(limit).await.map_err(storage_error)?))
}

async fn mark<I: Inbox>(
    State(api): State<Arc<Api<I>>>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(change): Json<StatusChangeDto>,
) -> Result<Json<InboxEntryDto>, StatusCode> {
    authorize(&api.token, &headers)?;
    let marked = api.inbox.mark(id, change.status).await;
    marked
        .map_err(storage_error)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn read_all<I: Inbox>(
    State(api): State<Arc<Api<I>>>,
    headers: HeaderMap,
) -> Result<Json<ReadAllDto>, StatusCode> {
    authorize(&api.token, &headers)?;
    let updated = api.inbox.read_all().await.map_err(storage_error)?;
    Ok(Json(ReadAllDto { updated }))
}

fn storage_error(error: anyhow::Error) -> StatusCode {
    eprintln!("Iron Vox notification history: {error:#}");
    StatusCode::SERVICE_UNAVAILABLE
}

#[cfg(test)]
mod tests;
