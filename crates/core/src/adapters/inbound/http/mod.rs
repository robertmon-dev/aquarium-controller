pub mod api;
pub mod auth;
pub mod cors;
pub mod handlers;
#[cfg(feature = "openapi")]
pub mod openapi;
pub mod routes;
pub mod sse;

use std::sync::Arc;
use std::time::Duration;

use picoserve::routing::PathRouter;
use picoserve::time::Duration as PicoDuration;
use picoserve::Router;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tracing::{info, warn};

use crate::ports::inbound::{
    CalibrationControl, Co2Control, DebugControl, HeaterControl, LightingControl,
    ProbeVoltageQuery, PumpControl, ReservoirControl, SumpLightControl, TelemetryQuery,
};

const HTTP_BUFFER_BYTES: usize = 2048;

pub struct HttpConfig {
    pub token: &'static str,
    pub max_connections: usize,
    pub sse_keepalive: Duration,
    pub cors_origin: &'static str,
}

#[allow(clippy::too_many_arguments)]
pub async fn run<Q, L, C, H, P, R, S, G>(
    listener: TcpListener,
    telemetry: Arc<Q>,
    lighting: Arc<L>,
    calibration: Arc<C>,
    heaters: Arc<H>,
    pumps: Arc<P>,
    reservoir: Arc<R>,
    sump_light: Arc<S>,
    co2: Arc<G>,
    config: HttpConfig,
) -> !
where
    Q: TelemetryQuery + ProbeVoltageQuery + 'static,
    L: LightingControl + 'static,
    C: CalibrationControl + 'static,
    H: HeaterControl + 'static,
    P: PumpControl + 'static,
    R: ReservoirControl + 'static,
    S: SumpLightControl + 'static,
    G: Co2Control + 'static,
{
    let router = routes::router(
        routes::AppState {
            telemetry,
            lighting,
            calibration,
            heaters,
            pumps,
            reservoir,
            sump_light,
            co2,
        },
        config.token,
        config.sse_keepalive,
        config.cors_origin,
    );

    serve(listener, router, config.max_connections).await
}

pub async fn run_debug<Q, C, D>(
    listener: TcpListener,
    telemetry: Arc<Q>,
    calibration: Arc<C>,
    debug: Arc<D>,
    config: HttpConfig,
) -> !
where
    Q: TelemetryQuery + ProbeVoltageQuery + 'static,
    C: CalibrationControl + 'static,
    D: DebugControl + 'static,
{
    let router = routes::debug_router(
        routes::DebugAppState {
            telemetry,
            calibration,
            debug,
        },
        config.token,
        config.sse_keepalive,
        config.cors_origin,
    );

    serve(listener, router, config.max_connections).await
}

async fn serve<R: PathRouter + 'static>(
    listener: TcpListener,
    router: Router<R>,
    max_connections: usize,
) -> ! {
    let router: &'static _ = Box::leak(Box::new(router));

    let server_config: &'static _ = Box::leak(Box::new(
        picoserve::Config::new(picoserve::Timeouts {
            start_read_request: PicoDuration::from_secs(5),
            persistent_start_read_request: PicoDuration::from_secs(1),
            read_request: PicoDuration::from_secs(3),
            write: PicoDuration::from_secs(5),
        })
        .keep_connection_alive(),
    ));

    let slots = Arc::new(Semaphore::new(max_connections));

    info!(slots = max_connections, "HTTP server listening");

    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                warn!(%error, "accept failed");
                continue;
            }
        };

        let permit = match Arc::clone(&slots).try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                warn!(%peer, "connection rejected: all slots busy");
                drop(stream);
                continue;
            }
        };

        let accepted_at = std::time::Instant::now();

        tokio::task::spawn_local(async move {
            let mut buffer = vec![0_u8; HTTP_BUFFER_BYTES];

            let result = Box::pin(
                picoserve::Server::new_tokio(router, server_config, &mut buffer).serve(stream),
            )
            .await;

            let total_ms = accepted_at.elapsed().as_millis();

            match result {
                Ok(_) => info!(%peer, total_ms, "connection closed"),
                Err(error) => info!(%peer, total_ms, ?error, "connection ended"),
            }

            drop(permit);
        });
    }
}
