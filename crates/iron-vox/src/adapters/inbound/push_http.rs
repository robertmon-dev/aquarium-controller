use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, put},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::sync::Arc;

use super::settings_http::authorize;
use crate::adapters::outbound::postgres::PostgresPreferences;
use crate::dto::PushSubscription;

struct Api {
    db: PostgresPreferences,
    token: String,
    public_key: String,
}

pub fn router(db: PostgresPreferences, token: String, public_key: String) -> Router {
    Router::new()
        .route("/iron-vox/push/key", get(key))
        .route(
            "/iron-vox/push/subscriptions",
            put(register).delete(unregister),
        )
        .with_state(Arc::new(Api {
            db,
            token,
            public_key,
        }))
}

async fn key(State(api): State<Arc<Api>>) -> Result<Json<String>, StatusCode> {
    if api.public_key.is_empty() {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    Ok(Json(api.public_key.clone()))
}

fn valid(sub: &PushSubscription) -> bool {
    match sub {
        PushSubscription::MobilePush { token } => {
            let inner = token
                .strip_prefix("ExponentPushToken[")
                .or_else(|| token.strip_prefix("ExpoPushToken["))
                .and_then(|t| t.strip_suffix(']'));
            inner.is_some_and(|s| {
                !s.is_empty()
                    && s.len() <= 256
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        }
        PushSubscription::WebPush {
            endpoint,
            p256dh,
            auth,
        } => {
            let Ok(url) = reqwest::Url::parse(endpoint) else {
                return false;
            };
            let allowed = url.host_str().is_some_and(|host| {
                host == "fcm.googleapis.com"
                    || host.ends_with(".push.services.mozilla.com")
                    || host == "web.push.apple.com"
                    || host.ends_with(".push.apple.com")
                    || host.ends_with(".notify.windows.com")
            });
            url.scheme() == "https"
                && allowed
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && endpoint.len() <= 2048
                && URL_SAFE_NO_PAD
                    .decode(p256dh)
                    .is_ok_and(|k| k.len() == 65 && k[0] == 4)
                && URL_SAFE_NO_PAD.decode(auth).is_ok_and(|k| k.len() == 16)
        }
    }
}

fn storage_error(error: anyhow::Error) -> StatusCode {
    eprintln!("Iron Vox push subscriptions: {error:#}");
    StatusCode::SERVICE_UNAVAILABLE
}

async fn register(
    State(api): State<Arc<Api>>,
    headers: HeaderMap,
    Json(sub): Json<PushSubscription>,
) -> Result<StatusCode, StatusCode> {
    authorize(&api.token, &headers)?;
    if !valid(&sub) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    api.db.register(&sub).await.map_err(storage_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unregister(
    State(api): State<Arc<Api>>,
    headers: HeaderMap,
    Json(sub): Json<PushSubscription>,
) -> Result<StatusCode, StatusCode> {
    authorize(&api.token, &headers)?;
    api.db.unregister(&sub).await.map_err(storage_error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
