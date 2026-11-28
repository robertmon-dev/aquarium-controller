use crate::domain::metrics::TankTelemetryDto;

#[utoipa::path(
    get,
    path = "/api/telemetry",
    tag = "telemetry",
    summary = "Latest telemetry snapshot",
    description = "The snapshot the controller last published. Raw probe voltages are not part of it; see `GET /api/probe`.",
    responses((status = 200, description = "Telemetry snapshot", body = TankTelemetryDto))
)]
pub(super) fn get_telemetry() {}

#[utoipa::path(
    get,
    path = "/api/events",
    tag = "telemetry",
    summary = "Telemetry stream (SSE)",
    description = "Server-sent events: one `telemetry` event with the snapshot right after connecting, another on every change, and keepalive comments in between. `EventSource` cannot set headers, so this route also accepts the token as `?token=`; every other route rejects that fallback.",
    security(("bearer" = []), ("token" = [])),
    responses((
        status = 200,
        description = "`event: telemetry` frames, each carrying a snapshot",
        content_type = "text/event-stream",
        body = TankTelemetryDto
    ))
)]
pub(super) fn stream_events() {}
