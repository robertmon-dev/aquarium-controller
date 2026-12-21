#![allow(dead_code)]

mod co2;
mod debug;
mod reservoir;

pub use co2::*;
#[allow(unused_imports)]
pub use debug::*;
pub use reservoir::*;

#[cfg(feature = "openapi")]
mod openapi;
#[cfg(feature = "openapi")]
#[allow(unused_imports)]
pub use openapi::*;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use aquarium_core::adapters::inbound::http::{self, HttpConfig};
use aquarium_core::adapters::outbound::memory::{
    InMemoryTelemetryStore, VolatileCalibrationStore, VolatileHeaterStore, VolatileLightingStore,
    VolatilePumpStore,
};
use aquarium_core::application::{
    CalibrationService, HeaterService, LightingService, PumpService, SumpLightService,
};
use aquarium_core::domain::calibration::{Calibration, PhCalibration};
use aquarium_core::domain::cron::CivilTime;
use aquarium_core::domain::heater::{HeaterSettings, ZoneSettings};
use aquarium_core::domain::lighting::LightingPalette;
use aquarium_core::domain::pump::PumpSettings;
use aquarium_core::ports::inbound::PumpControl;
use aquarium_core::ports::outbound::Clock;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use request_signing::{
    digest, format_authorization, format_digest, open_event, open_response, parse_authorization,
    response_key, sign, Authorization, Request,
};

pub const TOKEN: &str = "test-token";
pub const READ_TOKEN: &str = "test-read-token";
pub const TEST_BOOT: [u8; 8] = [0xb0, 0x07, 0, 0, 0, 0, 0, 1];
pub const ORIGIN: &str = "http://localhost:8081";
pub const OVERRIDE_PATH: &str = "/api/lighting/override";

pub fn config() -> HttpConfig {
    HttpConfig {
        token: TOKEN,
        read_token: READ_TOKEN,
        boot: TEST_BOOT,
        fill_random: test_random,
        scratch: heap_buffer,
        max_connections: 4,
        sse_keepalive: Duration::from_secs(15),
        cors_origin: ORIGIN,
    }
}

pub fn test_random(out: &mut [u8]) {
    static NEXT: AtomicU8 = AtomicU8::new(1);
    for byte in out {
        *byte = NEXT.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn heap_buffer(len: usize) -> Box<[u8]> {
    vec![0; len].into_boxed_slice()
}

pub fn fresh_nonce() -> [u8; 16] {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let count = NEXT.fetch_add(1, Ordering::Relaxed).to_be_bytes();
    let mut nonce = [0; 16];
    nonce[..8].copy_from_slice(&count);
    nonce[8..].copy_from_slice(&count);
    nonce
}

pub type TestCalibration = CalibrationService<VolatileCalibrationStore>;

pub fn calibration_defaults() -> Calibration {
    Calibration {
        ph: PhCalibration {
            neutral_volts: 1.500,
            acid_volts: 1.67748,
            calibrated_at_celsius: 25.0,
        },
        makeup_tank_celsius: 25.0,
        tds_factor: 1.0,
    }
}

pub type TestLighting = LightingService<VolatileLightingStore>;

pub fn lighting() -> Arc<TestLighting> {
    Arc::new(LightingService::new(
        LightingPalette::DEFAULT,
        VolatileLightingStore::default(),
    ))
}

pub async fn start(store: Arc<InMemoryTelemetryStore>) -> SocketAddr {
    start_with_lighting(store, lighting()).await
}

pub async fn start_with_lighting(
    store: Arc<InMemoryTelemetryStore>,
    lighting: Arc<TestLighting>,
) -> SocketAddr {
    let calibration = Arc::new(CalibrationService::new(
        calibration_defaults(),
        VolatileCalibrationStore::default(),
    ));

    start_with_calibration(store, lighting, calibration).await
}

pub type TestHeaters = HeaterService<VolatileHeaterStore>;

pub fn heater_defaults() -> HeaterSettings {
    HeaterSettings {
        tank: ZoneSettings {
            target_celsius: 27.0,
            hysteresis_celsius: 0.5,
        },
        sump: ZoneSettings {
            target_celsius: 26.0,
            hysteresis_celsius: 0.5,
        },
        cutoff_celsius: 30.0,
    }
}

pub fn heaters() -> Arc<TestHeaters> {
    Arc::new(HeaterService::new(
        heater_defaults(),
        VolatileHeaterStore::default(),
    ))
}

pub const PUMP_EPOCH: u64 = 1_700_000_000;

pub struct FixedClock;

impl Clock for FixedClock {
    fn epoch_seconds(&self) -> Option<u64> {
        Some(PUMP_EPOCH)
    }

    fn uptime_seconds(&self) -> u64 {
        0
    }

    fn local_minute_of_day(&self) -> Option<u16> {
        None
    }

    fn local_month(&self) -> Option<u8> {
        None
    }

    fn local_civil_time(&self) -> Option<CivilTime> {
        None
    }
}

pub type TestPumps = PumpService<VolatilePumpStore, FixedClock>;

pub fn pumps() -> Arc<TestPumps> {
    Arc::new(PumpService::new(
        PumpSettings::DEFAULT,
        VolatilePumpStore::default(),
        FixedClock,
        None,
    ))
}

pub async fn start_with_pumps(pumps: Arc<TestPumps>) -> SocketAddr {
    start_with_all(
        Arc::new(InMemoryTelemetryStore::new()),
        lighting(),
        Arc::new(CalibrationService::new(
            calibration_defaults(),
            VolatileCalibrationStore::default(),
        )),
        heaters(),
        pumps,
    )
    .await
}

pub async fn start_with_calibration(
    store: Arc<InMemoryTelemetryStore>,
    lighting: Arc<TestLighting>,
    calibration: Arc<TestCalibration>,
) -> SocketAddr {
    start_with_all(store, lighting, calibration, heaters(), pumps()).await
}

pub async fn start_with_heaters(heaters: Arc<TestHeaters>) -> SocketAddr {
    start_with_all(
        Arc::new(InMemoryTelemetryStore::new()),
        lighting(),
        Arc::new(CalibrationService::new(
            calibration_defaults(),
            VolatileCalibrationStore::default(),
        )),
        heaters,
        pumps(),
    )
    .await
}

pub async fn start_with_all(
    store: Arc<InMemoryTelemetryStore>,
    lighting: Arc<TestLighting>,
    calibration: Arc<TestCalibration>,
    heaters: Arc<TestHeaters>,
    pumps: Arc<TestPumps>,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    tokio::task::spawn_local(http::run(
        listener,
        store,
        lighting,
        calibration,
        heaters,
        pumps,
        reservoir(),
        sump_light(),
        co2(),
        config(),
    ));

    addr
}

pub async fn start_with_config(config: HttpConfig) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    tokio::task::spawn_local(http::run(
        listener,
        Arc::new(InMemoryTelemetryStore::new()),
        lighting(),
        Arc::new(CalibrationService::new(
            calibration_defaults(),
            VolatileCalibrationStore::default(),
        )),
        heaters(),
        pumps(),
        reservoir(),
        sump_light(),
        co2(),
        config,
    ));

    addr
}

pub fn sump_light() -> Arc<SumpLightService> {
    Arc::new(SumpLightService::new())
}

pub async fn start_with_sump_light(sump: Arc<SumpLightService>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    tokio::task::spawn_local(http::run(
        listener,
        Arc::new(InMemoryTelemetryStore::new()),
        lighting(),
        Arc::new(CalibrationService::new(
            calibration_defaults(),
            VolatileCalibrationStore::default(),
        )),
        heaters(),
        pumps(),
        reservoir(),
        sump,
        co2(),
        config(),
    ));

    addr
}

pub async fn start_with_pump_control<P: PumpControl + 'static>(pumps: Arc<P>) -> SocketAddr {
    serve_pump_control(pumps).await.0
}

pub async fn serve_pump_control<P: PumpControl + 'static>(
    pumps: Arc<P>,
) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    let server = tokio::task::spawn_local(async move {
        http::run(
            listener,
            Arc::new(InMemoryTelemetryStore::new()),
            lighting(),
            Arc::new(CalibrationService::new(
                calibration_defaults(),
                VolatileCalibrationStore::default(),
            )),
            heaters(),
            pumps,
            reservoir(),
            sump_light(),
            co2(),
            config(),
        )
        .await;
    });

    (addr, server)
}

pub struct Signing {
    pub boot: [u8; 8],
    pub ts: u32,
    pub nonce: [u8; 16],
}

impl Signing {
    pub fn fresh() -> Self {
        Self {
            boot: TEST_BOOT,
            ts: 0,
            nonce: fresh_nonce(),
        }
    }
}

pub fn auth_lines(
    key: &str,
    method: &str,
    path: &str,
    payload: &[u8],
    signing: &Signing,
) -> String {
    let request = Request {
        method,
        target: path,
        boot: signing.boot,
        ts: signing.ts,
        nonce: signing.nonce,
        digest: digest(payload),
    };
    let auth = Authorization {
        boot: signing.boot,
        ts: signing.ts,
        nonce: signing.nonce,
        sig: sign(key.as_bytes(), &request),
    };
    format!(
        "Authorization: {}\r\nContent-Digest: {}\r\n",
        format_authorization(&auth),
        format_digest(&request.digest)
    )
}

pub fn signed_body(method: &str, path: &str, key: &str, json: &str, signing: &Signing) -> String {
    let auth_lines = auth_lines(key, method, path, json.as_bytes(), signing);
    format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{auth_lines}\
         Content-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{json}",
        json.len()
    )
}

pub fn body(method: &str, path: &str, auth: Option<&str>, json: &str) -> String {
    match auth {
        Some(key) => signed_body(method, path, key, json, &Signing::fresh()),
        None => format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{json}",
            json.len()
        ),
    }
}

pub fn signed_get(path: &str, key: &str, signing: &Signing) -> String {
    let auth_lines = auth_lines(key, "GET", path, b"", signing);
    format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n{auth_lines}Connection: close\r\n\r\n")
}

pub fn get(path: &str, auth: Option<&str>) -> String {
    match auth {
        Some(key) => signed_get(path, key, &Signing::fresh()),
        None => format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"),
    }
}

pub fn response_body(response: &str) -> &str {
    response.split_once("\r\n\r\n").map_or("", |(_, body)| body)
}

pub const KEYS: [&str; 2] = [TOKEN, READ_TOKEN];

pub async fn raw_wire(addr: SocketAddr, request: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    stream.write_all(request.as_bytes()).await.expect("write");
    let mut buf = Vec::new();
    let _ = tokio::time::timeout(Duration::from_millis(500), stream.read_to_end(&mut buf)).await;
    buf
}

pub async fn raw(addr: SocketAddr, request: &str) -> String {
    let wire = raw_wire(addr, request).await;
    match request_nonce(request) {
        Some(nonce) => unseal(&wire, &nonce, request_path(request)),
        None => String::from_utf8_lossy(&wire).into_owned(),
    }
}

pub fn request_path(request: &str) -> &str {
    let target = request.split_whitespace().nth(1).unwrap_or_default();
    target.split('?').next().unwrap_or_default()
}

pub fn request_nonce(request: &str) -> Option<[u8; 16]> {
    let header = request
        .lines()
        .find_map(|line| line.strip_prefix("Authorization: "))?;
    parse_authorization(header).map(|auth| auth.nonce)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn dechunk(mut payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(line_end) = find(payload, b"\r\n") {
        let size_text = std::str::from_utf8(&payload[..line_end]).expect("chunk size is ascii");
        let size = usize::from_str_radix(size_text.trim(), 16).expect("chunk size is hex");
        if size == 0 {
            break;
        }
        let start = line_end + 2;
        out.extend_from_slice(payload.get(start..start + size).expect("truncated chunk"));
        payload = payload
            .get(start + size + 2..)
            .expect("chunk is missing its CRLF");
    }
    out
}

fn unseal(wire: &[u8], nonce: &[u8; 16], path: &str) -> String {
    let Some(split) = find(wire, b"\r\n\r\n") else {
        panic!(
            "a signed request to {path} got no complete response: {}",
            String::from_utf8_lossy(wire)
        );
    };
    let head = String::from_utf8_lossy(&wire[..split]).into_owned();
    let payload = &wire[split + 4..];
    if head.contains("text/event-stream") {
        return format!("{head}\r\n\r\n{}", open_events(payload, nonce));
    }
    if !head.contains("application/octet-stream") {
        let plaintext = String::from_utf8_lossy(wire).into_owned();
        assert!(
            head.starts_with("HTTP/1.1 401") || path == "/api/auth/clock",
            "a signed request to {path} got a plaintext response: {plaintext}"
        );
        return plaintext;
    }
    let sealed = dechunk(payload);
    let (status, body) = KEYS
        .iter()
        .find_map(|key| open_response(&response_key(key.as_bytes()), nonce, &sealed))
        .expect("a sealed response opens under one of the test keys");
    let mut out = format!("HTTP/1.1 {status} \r\n");
    for line in head.lines().skip(1) {
        if !line.starts_with("Content-Type") && !line.starts_with("Transfer-Encoding") {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out.push_str("\r\n");
    out.push_str(&String::from_utf8_lossy(&body));
    out
}

fn open_events(payload: &[u8], nonce: &[u8; 16]) -> String {
    let mut seq = 0;
    let mut out = String::new();
    for line in String::from_utf8_lossy(payload).split_inclusive('\n') {
        let Some(data) = line.strip_prefix("data:").filter(|_| line.ends_with('\n')) else {
            out.push_str(line);
            continue;
        };
        let sealed = STANDARD.decode(data.trim()).expect("event data is base64");
        let plain = KEYS
            .iter()
            .find_map(|key| open_event(&response_key(key.as_bytes()), nonce, seq, &sealed))
            .expect("an event opens under one of the test keys, in order");
        seq += 1;
        out.push_str("data:");
        out.push_str(&String::from_utf8_lossy(&plain));
        out.push('\n');
    }
    out
}

pub fn preflight(path: &str, method: &str) -> String {
    format!(
        "OPTIONS {path} HTTP/1.1\r\nHost: localhost\r\nOrigin: {ORIGIN}\r\n\
         Access-Control-Request-Method: {method}\r\n\
         Access-Control-Request-Headers: authorization\r\n\
         Connection: close\r\n\r\n"
    )
}
