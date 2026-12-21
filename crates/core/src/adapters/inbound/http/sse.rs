use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use picoserve::io::Write;
use picoserve::response::sse::{EventData, EventDataWriter, EventSource, EventWriter};
use request_signing::{event_aad, seal_frame, SEAL_NONCE_LEN, TAG_LEN};
use tokio::sync::watch;

use crate::adapters::inbound::http::context::{verified, VerifiedRequest};
use crate::adapters::inbound::http::scratch::borrow_scratch;
use crate::domain::metrics::TankTelemetryDto;

pub struct TelemetryEventSource {
    rx: watch::Receiver<TankTelemetryDto>,
    keepalive: Duration,
}

impl TelemetryEventSource {
    pub fn new(rx: watch::Receiver<TankTelemetryDto>, keepalive: Duration) -> Self {
        Self { rx, keepalive }
    }
}

impl EventSource for TelemetryEventSource {
    async fn write_events<W: Write>(
        mut self,
        mut writer: EventWriter<'_, W>,
    ) -> Result<(), W::Error> {
        let (Some(request), Some(mut scratch)) = (verified(), borrow_scratch()) else {
            tracing::error!("event stream without a verified request or a scratch buffer");
            return Ok(());
        };
        let mut seq = 0u32;
        let mut snapshot = Box::new(self.rx.borrow_and_update().clone());
        if !write_sealed(&mut writer, &mut scratch, &request, &mut seq, &snapshot).await? {
            return Ok(());
        }

        loop {
            match tokio::time::timeout(self.keepalive, self.rx.changed()).await {
                Ok(Ok(())) => {
                    (*snapshot).clone_from(&self.rx.borrow_and_update());
                    if !write_sealed(&mut writer, &mut scratch, &request, &mut seq, &snapshot)
                        .await?
                    {
                        return Ok(());
                    }
                }
                Ok(Err(_)) => return Ok(()),
                Err(_) => writer.write_keepalive().await?,
            }
        }
    }
}

const CHUNK_BYTES: usize = 192;
const ENCODED_CHUNK_BYTES: usize = CHUNK_BYTES / 3 * 4;

struct Base64Frame<'a>(&'a [u8]);

impl EventData for Base64Frame<'_> {
    async fn write_to<W: Write>(self, writer: &mut EventDataWriter<W>) -> Result<(), W::Error> {
        let mut encoded = [0u8; ENCODED_CHUNK_BYTES];
        for chunk in self.0.chunks(CHUNK_BYTES) {
            let Ok(len) = STANDARD.encode_slice(chunk, &mut encoded) else {
                tracing::error!("base64 chunk does not fit its buffer");
                return Ok(());
            };
            let Ok(text) = std::str::from_utf8(&encoded[..len]) else {
                return Ok(());
            };
            writer.write(text).await?;
        }
        Ok(())
    }
}

async fn write_sealed<W: Write>(
    writer: &mut EventWriter<'_, W>,
    scratch: &mut [u8],
    request: &VerifiedRequest,
    seq: &mut u32,
    snapshot: &TankTelemetryDto,
) -> Result<bool, W::Error> {
    let Some(next) = seq.checked_add(1) else {
        tracing::error!("event sequence exhausted, closing the stream");
        return Ok(false);
    };
    let sealed_len = match seal_event(scratch, request, *seq, snapshot) {
        Ok(len) => len,
        Err(failure) => {
            tracing::error!(?failure, "telemetry event not sent");
            writer.write_keepalive().await?;
            return Ok(true);
        }
    };
    *seq = next;
    writer
        .write_event("telemetry", Base64Frame(&scratch[..sealed_len]))
        .await?;
    writer.flush().await?;
    Ok(true)
}

#[derive(Debug)]
enum SealFailure {
    BufferTooSmall,
    Serialize,
    Seal,
}

fn seal_event(
    scratch: &mut [u8],
    request: &VerifiedRequest,
    seq: u32,
    snapshot: &TankTelemetryDto,
) -> Result<usize, SealFailure> {
    let end = scratch
        .len()
        .checked_sub(TAG_LEN)
        .ok_or(SealFailure::BufferTooSmall)?;
    let window = scratch
        .get_mut(SEAL_NONCE_LEN..end)
        .ok_or(SealFailure::BufferTooSmall)?;
    let mut cursor = std::io::Cursor::new(window);
    serde_json::to_writer(&mut cursor, snapshot).map_err(|error| {
        if error.is_io() {
            SealFailure::BufferTooSmall
        } else {
            SealFailure::Serialize
        }
    })?;
    let len = usize::try_from(cursor.position()).map_err(|_| SealFailure::Serialize)?;
    let mut seal_nonce = [0u8; SEAL_NONCE_LEN];
    (request.fill_random)(&mut seal_nonce);
    seal_frame(
        &request.response_key,
        seal_nonce,
        &event_aad(&request.nonce, seq),
        scratch,
        len,
    )
    .ok_or(SealFailure::Seal)
}
