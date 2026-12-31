use picoserve::io::{Read, Write};
use picoserve::response::{Body, Connection, HeadersIter, Response, ResponseWriter, StatusCode};
use picoserve::ResponseSent;
use request_signing::{response_aad, seal_frame, SEAL_NONCE_LEN, TAG_LEN};

use crate::adapters::inbound::http::context::VerifiedRequest;
use crate::adapters::inbound::http::scratch::{borrow_scratch, CaptureWriter};

const STATUS_LEN: usize = 2;
const BODY_START: usize = SEAL_NONCE_LEN + STATUS_LEN;
const SEALED_HEADERS: [(&str, &str); 2] = [
    ("Content-Type", "application/octet-stream"),
    ("Transfer-Encoding", "chunked"),
];
const TOO_LARGE: &[u8] = b"response too large\n";

pub struct SealingWriter<'r, W> {
    verified: VerifiedRequest,
    route: &'r str,
    inner: W,
}

impl<'r, W> SealingWriter<'r, W> {
    pub fn new(verified: VerifiedRequest, route: &'r str, inner: W) -> Self {
        Self {
            verified,
            route,
            inner,
        }
    }
}

impl<W: ResponseWriter> ResponseWriter for SealingWriter<'_, W> {
    type Error = W::Error;

    async fn write_response<R: Read<Error = Self::Error>, H: HeadersIter, B: Body>(
        self,
        connection: Connection<'_, R>,
        response: Response<H, B>,
    ) -> Result<ResponseSent, Self::Error> {
        let (status, _handler_headers, body) = response.into_parts();
        let wire = if matches!(status.as_u16(), 100..=199 | 204 | 205 | 304) {
            StatusCode::OK
        } else {
            status
        };
        let sealed = SealedBody {
            verified: self.verified,
            route: self.route,
            status,
            inner: body,
        };
        self.inner
            .write_response(
                connection,
                Response::from_parts(wire, SEALED_HEADERS, sealed),
            )
            .await
    }
}

struct SealedBody<'r, B> {
    verified: VerifiedRequest,
    route: &'r str,
    status: StatusCode,
    inner: B,
}

impl<B: Body> Body for SealedBody<'_, B> {
    async fn write_response_body<R: Read, W: Write<Error = R::Error>>(
        self,
        connection: Connection<'_, R>,
        mut writer: W,
    ) -> Result<(), W::Error> {
        let Some(mut scratch) = borrow_scratch() else {
            tracing::error!("no scratch buffer for a sealed response");
            return write_chunk(&mut writer, &[]).await;
        };
        let limit = scratch.len() - TAG_LEN;
        let mut capture = CaptureWriter::<R::Error>::new(&mut scratch[BODY_START..limit]);
        self.inner
            .write_response_body(connection, &mut capture)
            .await?;
        let (status, body_len) = match capture.finish() {
            Some(len) => (self.status, len),
            None => {
                tracing::error!(
                    route = self.route,
                    limit = limit - BODY_START,
                    "sealed response overflowed the scratch buffer"
                );
                scratch[BODY_START..BODY_START + TOO_LARGE.len()].copy_from_slice(TOO_LARGE);
                (StatusCode::INTERNAL_SERVER_ERROR, TOO_LARGE.len())
            }
        };
        scratch[SEAL_NONCE_LEN..BODY_START].copy_from_slice(&status.as_u16().to_be_bytes());
        let mut seal_nonce = [0u8; SEAL_NONCE_LEN];
        (self.verified.fill_random)(&mut seal_nonce);
        let aad = response_aad(&self.verified.nonce);
        match seal_frame(
            &self.verified.response_key,
            seal_nonce,
            &aad,
            &mut scratch,
            STATUS_LEN + body_len,
        ) {
            Some(sealed_len) => write_chunk(&mut writer, &scratch[..sealed_len]).await,
            None => {
                tracing::error!("sealing the response failed");
                write_chunk(&mut writer, &[]).await
            }
        }
    }
}

async fn write_chunk<W: Write>(writer: &mut W, data: &[u8]) -> Result<(), W::Error> {
    if !data.is_empty() {
        writer
            .write_fmt(format_args!("{:x}\r\n", data.len()))
            .await?;
        writer.write_all(data).await?;
        writer.write_all(b"\r\n").await?;
    }
    writer.write_all(b"0\r\n\r\n").await?;
    writer.flush().await
}
