use anyhow::Context;
use aquarium_controller::adapters::outbound::influx::InfluxWriter;
use aquarium_controller::infrastructure::wifi::WifiManager;
use aquarium_core::adapters::inbound::http::HttpConfig;
use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;
use aquarium_core::application::{export_loop, MetricsExporter};
use aquarium_core::domain::pump::OperationEvent;
use aquarium_core::domain::reservoir::FillEvent;
use aquarium_core::ports::inbound::TelemetryQuery;
use esp_idf_hal::modem::Modem;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use std::future::Future;
use tokio::sync::mpsc;
use tracing::info;

use crate::SETTINGS;

pub(super) fn wifi(
    modem: Modem<'static>,
    nvs_partition: Option<EspDefaultNvsPartition>,
) -> anyhow::Result<Option<impl Future<Output = ()>>> {
    let components = &SETTINGS.components;
    let wifi = if components.wifi.is_initialized() {
        let sys_loop = EspSystemEventLoop::take().context("System event loop already taken")?;

        Some(
            WifiManager::new(modem, sys_loop, nvs_partition, &SETTINGS.wifi)
                .context("Failed to initialize WiFi")?,
        )
    } else {
        None
    };
    Ok(match (wifi, components.wifi.is_running()) {
        (Some(wifi), true) => Some(wifi.run()),
        (Some(_), false) => {
            info!("WiFi initialized but not connecting");
            None
        }
        (None, _) => None,
    })
}

pub(super) fn export_events<T>() -> (
    Option<mpsc::UnboundedSender<T>>,
    Option<mpsc::UnboundedReceiver<T>>,
) {
    if SETTINGS.influx.is_some() && SETTINGS.components.influx.is_running() {
        let (sender, receiver) = mpsc::unbounded_channel();
        (Some(sender), Some(receiver))
    } else {
        (None, None)
    }
}

pub(super) fn export(
    store: &InMemoryTelemetryStore,
    pump_events_rx: Option<mpsc::UnboundedReceiver<OperationEvent>>,
    fill_events_rx: Option<mpsc::UnboundedReceiver<FillEvent>>,
) -> anyhow::Result<Option<impl Future<Output = ()>>> {
    let components = &SETTINGS.components;
    Ok(
        match (&SETTINGS.influx, components.influx.is_initialized()) {
            (Some(influx), true) => {
                let writer =
                    InfluxWriter::spawn(influx).context("Failed to start the Influx worker")?;

                if components.influx.is_running() {
                    info!(bucket = influx.bucket, "InfluxDB export running");
                    Some(export_loop(
                        MetricsExporter::new(
                            writer,
                            influx.buffer_capacity,
                            influx.batch_max_snapshots,
                            influx.retry_backoff,
                        ),
                        store.subscribe(),
                        pump_events_rx
                            .context("pump events are not wired for the Influx export")?,
                        fill_events_rx
                            .context("fill events are not wired for the Influx export")?,
                    ))
                } else {
                    info!("InfluxDB worker started but not exporting");
                    None
                }
            }
            (None, true) => {
                info!(
                "InfluxDB export unconfigured: set INFLUX_URL, INFLUX_ORG, INFLUX_BUCKET, INFLUX_TOKEN"
            );
                None
            }
            (_, false) => None,
        },
    )
}

pub(super) fn http_config() -> HttpConfig {
    HttpConfig {
        token: SETTINGS.http.token.expose(),
        read_token: SETTINGS.http.read_token.expose(),
        boot: boot_id(),
        fill_random,
        scratch: psram_buffer,
        max_connections: SETTINGS.http.max_connections,
        sse_keepalive: SETTINGS.http.sse_keepalive,
        cors_origin: SETTINGS.http.cors_origin,
    }
}

fn boot_id() -> [u8; 8] {
    let mut boot = [0; 8];
    fill_random(&mut boot);
    boot
}

fn fill_random(out: &mut [u8]) {
    unsafe { esp_idf_svc::sys::esp_fill_random(out.as_mut_ptr().cast(), out.len()) }
}

fn psram_buffer(len: usize) -> Box<[u8]> {
    use esp_idf_svc::sys::{heap_caps_calloc, MALLOC_CAP_8BIT, MALLOC_CAP_SPIRAM};
    let ptr = unsafe { heap_caps_calloc(1, len, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT) }.cast::<u8>();
    assert!(!ptr.is_null(), "PSRAM could not supply {len} bytes");
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) }
}

pub(super) fn spawn_http<F, T>(
    listener: std::net::TcpListener,
    serve: impl FnOnce(tokio::net::TcpListener) -> F + Send + 'static,
) -> anyhow::Result<()>
where
    F: Future<Output = T>,
{
    use aquarium_controller::infrastructure::worker::spawn_worker;
    use esp_idf_hal::task::thread::MallocCap;
    use tokio::task::LocalSet;

    listener.set_nonblocking(true)?;
    let (ready, startup) = std::sync::mpsc::sync_channel(1);
    spawn_worker(c"http", MallocCap::Spiram, 256 * 1024, move || {
        let init = || -> anyhow::Result<_> {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let listener = {
                let _guard = runtime.enter();
                tokio::net::TcpListener::from_std(listener)?
            };
            Ok((runtime, listener))
        };
        match init() {
            Ok((runtime, listener)) => {
                if ready.send(Ok(())).is_ok() {
                    runtime.block_on(LocalSet::new().run_until(async move {
                        let server = Box::pin(serve(listener));
                        tokio::select! {
                            _ = server => (),
                            _ = super::monitoring::health_watch("http") => (),
                        }
                    }));
                }
            }
            Err(error) => {
                let _ = ready.send(Err(error));
            }
        }
    })?;
    startup
        .recv()
        .context("HTTP worker exited during startup")?
}
