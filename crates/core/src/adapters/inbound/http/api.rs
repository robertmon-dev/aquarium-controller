use std::future::Future;
use std::pin::Pin;

use picoserve::io::Read;
use picoserve::request::RequestParts;
use picoserve::response::{IntoResponse, NoContent, ResponseWriter, StatusCode};
use picoserve::routing::{Layer, Next};
use picoserve::ResponseSent;

use crate::adapters::inbound::http::auth::{Authenticator, Verdict, CLOCK_PATH, EVENTS_PATH};
use crate::adapters::inbound::http::context::VERIFIED;
use crate::adapters::inbound::http::cors::CorsPolicy;
use crate::adapters::inbound::http::sealed::SealingWriter;

pub struct ApiLayer {
    auth: Authenticator,
    cors: CorsPolicy,
}

impl ApiLayer {
    pub fn new(auth: Authenticator, origin: &'static str) -> Self {
        Self {
            auth,
            cors: CorsPolicy::new(origin),
        }
    }
}

impl<State, PathParameters> Layer<State, PathParameters> for ApiLayer {
    type NextState = State;
    type NextPathParameters = PathParameters;

    async fn call_layer<
        'a,
        R: Read + 'a,
        NextLayer: Next<'a, R, Self::NextState, Self::NextPathParameters>,
        W: ResponseWriter<Error = R::Error>,
    >(
        &self,
        next: NextLayer,
        state: &State,
        path_parameters: PathParameters,
        request_parts: RequestParts<'_>,
        response_writer: W,
    ) -> Result<ResponseSent, W::Error> {
        if request_parts.method() == "OPTIONS" {
            return (
                StatusCode::NO_CONTENT,
                self.cors.preflight_headers(),
                NoContent,
            )
                .write_to(next.into_connection().await?, response_writer)
                .await;
        }

        let writer = self.cors.writer(response_writer);

        if request_parts.path() == CLOCK_PATH {
            return box_call(|| next.run(state, path_parameters, writer)).await;
        }

        match self.auth.check(&request_parts) {
            Verdict::Rejected(rejection) => {
                (StatusCode::UNAUTHORIZED, rejection.body())
                    .write_to(next.into_connection().await?, writer)
                    .await
            }
            Verdict::Refused(verified, refusal) => {
                let writer = SealingWriter::new(verified, request_parts.path().encoded(), writer);
                VERIFIED
                    .scope(verified, async move {
                        (refusal.status(), refusal.body())
                            .write_to(next.into_connection().await?, writer)
                            .await
                    })
                    .await
            }
            Verdict::Allowed(verified)
                if request_parts.method() == "GET" && request_parts.path() == EVENTS_PATH =>
            {
                VERIFIED
                    .scope(
                        verified,
                        box_call(|| next.run(state, path_parameters, writer)),
                    )
                    .await
            }
            Verdict::Allowed(verified) => {
                let writer = SealingWriter::new(verified, request_parts.path().encoded(), writer);
                VERIFIED
                    .scope(
                        verified,
                        box_call(|| next.run(state, path_parameters, writer)),
                    )
                    .await
            }
        }
    }
}

pub struct BoxLayer;

impl<State, PathParameters> Layer<State, PathParameters> for BoxLayer {
    type NextState = State;
    type NextPathParameters = PathParameters;

    async fn call_layer<
        'a,
        R: Read + 'a,
        NextLayer: Next<'a, R, Self::NextState, Self::NextPathParameters>,
        W: ResponseWriter<Error = R::Error>,
    >(
        &self,
        next: NextLayer,
        state: &State,
        path_parameters: PathParameters,
        _request_parts: RequestParts<'_>,
        response_writer: W,
    ) -> Result<ResponseSent, W::Error> {
        box_call(|| next.run(state, path_parameters, response_writer)).await
    }
}

#[inline(never)]
fn box_call<'f, F: Future + 'f>(
    build: impl FnOnce() -> F,
) -> Pin<Box<dyn Future<Output = F::Output> + 'f>> {
    Box::pin(build())
}
