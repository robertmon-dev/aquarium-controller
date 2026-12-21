use picoserve::extract::{FromRequest, JsonRejection};
use picoserve::io::Read;
use picoserve::request::{RequestBody, RequestParts};
use picoserve::response::{Connection, IntoResponse, ResponseWriter, StatusCode};
use picoserve::ResponseSent;

use crate::adapters::inbound::http::context::verified;

const UNESCAPE_BUFFER_BYTES: usize = 32;

pub struct SignedJson<T>(pub T);

pub enum SignedJsonRejection {
    Json(JsonRejection),
    DigestMismatch,
}

impl IntoResponse for SignedJsonRejection {
    async fn write_to<R: Read, W: ResponseWriter<Error = R::Error>>(
        self,
        connection: Connection<'_, R>,
        response_writer: W,
    ) -> Result<ResponseSent, W::Error> {
        match self {
            Self::Json(rejection) => rejection.write_to(connection, response_writer).await,
            Self::DigestMismatch => {
                (
                    StatusCode::BAD_REQUEST,
                    "body does not match Content-Digest\n",
                )
                    .write_to(connection, response_writer)
                    .await
            }
        }
    }
}

impl<'r, State, T: serde::Deserialize<'r>> FromRequest<'r, State> for SignedJson<T> {
    type Rejection = SignedJsonRejection;

    async fn from_request<R: Read>(
        _state: &'r State,
        _request_parts: RequestParts<'r>,
        request_body: RequestBody<'r, R>,
    ) -> Result<Self, Self::Rejection> {
        let bytes = request_body
            .read_all()
            .await
            .map_err(|error| SignedJsonRejection::Json(JsonRejection::IoError(error)))?;
        let Some(request) = verified() else {
            tracing::error!("SignedJson used on a route without a verified request");
            return Err(SignedJsonRejection::DigestMismatch);
        };
        if request.digest != request_signing::digest(bytes) {
            return Err(SignedJsonRejection::DigestMismatch);
        }
        serde_json_core::from_slice_escaped(bytes, &mut [0; UNESCAPE_BUFFER_BYTES])
            .map(|(value, _)| Self(value))
            .map_err(|error| SignedJsonRejection::Json(JsonRejection::DeserializationError(error)))
    }
}
