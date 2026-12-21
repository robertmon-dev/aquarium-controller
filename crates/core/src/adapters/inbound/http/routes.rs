use std::sync::Arc;
use std::time::Duration;

use picoserve::extract::{FromRef, State};
use picoserve::routing::{delete, get, parse_path_segment, post, put, PathRouter};
use picoserve::Router;

use crate::adapters::inbound::http::api::{ApiLayer, BoxLayer};
use crate::adapters::inbound::http::auth::{Authenticator, CLOCK_PATH};
use crate::adapters::inbound::http::clock::DeviceClock;
use crate::adapters::inbound::http::handlers;
use crate::domain::heater::HeaterId;
use crate::domain::lighting::RgbwChannel;
use crate::domain::pump::PumpId;
use crate::domain::reservoir::{OverrideTarget, ReservoirChannel};
use crate::ports::inbound::{
    CalibrationControl, Co2Control, DebugControl, HeaterControl, LightingControl,
    ProbeVoltageQuery, PumpControl, ReservoirControl, SumpLightControl, TelemetryQuery,
};

pub struct AppState<Q, L, C, H, P, R, S, G> {
    pub telemetry: Arc<Q>,
    pub lighting: Arc<L>,
    pub calibration: Arc<C>,
    pub heaters: Arc<H>,
    pub pumps: Arc<P>,
    pub reservoir: Arc<R>,
    pub sump_light: Arc<S>,
    pub co2: Arc<G>,
}

pub struct LightingState<L>(pub Arc<L>);

pub struct CalibrationState<C>(pub Arc<C>);

pub struct HeaterState<H>(pub Arc<H>);

pub struct PumpState<P>(pub Arc<P>);

pub struct ReservoirState<R>(pub Arc<R>);

pub struct SumpLightState<S>(pub Arc<S>);

pub struct Co2State<G>(pub Arc<G>);

pub struct DebugState<D>(pub Arc<D>);

pub struct DebugAppState<Q, C, D> {
    pub telemetry: Arc<Q>,
    pub calibration: Arc<C>,
    pub debug: Arc<D>,
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for Arc<Q> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        Arc::clone(&input.telemetry)
    }
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for LightingState<L> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        LightingState(Arc::clone(&input.lighting))
    }
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for HeaterState<H> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        HeaterState(Arc::clone(&input.heaters))
    }
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for PumpState<P> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        PumpState(Arc::clone(&input.pumps))
    }
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for CalibrationState<C> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        CalibrationState(Arc::clone(&input.calibration))
    }
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for ReservoirState<R> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        ReservoirState(Arc::clone(&input.reservoir))
    }
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for SumpLightState<S> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        SumpLightState(Arc::clone(&input.sump_light))
    }
}

impl<Q, L, C, H, P, R, S, G> FromRef<AppState<Q, L, C, H, P, R, S, G>> for Co2State<G> {
    fn from_ref(input: &AppState<Q, L, C, H, P, R, S, G>) -> Self {
        Co2State(Arc::clone(&input.co2))
    }
}

impl<Q, C, D> FromRef<DebugAppState<Q, C, D>> for Arc<Q> {
    fn from_ref(input: &DebugAppState<Q, C, D>) -> Self {
        Arc::clone(&input.telemetry)
    }
}

impl<Q, C, D> FromRef<DebugAppState<Q, C, D>> for CalibrationState<C> {
    fn from_ref(input: &DebugAppState<Q, C, D>) -> Self {
        CalibrationState(Arc::clone(&input.calibration))
    }
}

impl<Q, C, D> FromRef<DebugAppState<Q, C, D>> for DebugState<D> {
    fn from_ref(input: &DebugAppState<Q, C, D>) -> Self {
        DebugState(Arc::clone(&input.debug))
    }
}

fn read_routes<St, Q>(
    sse_keepalive: Duration,
    clock: DeviceClock,
) -> Router<impl PathRouter<St>, St>
where
    St: 'static,
    Q: TelemetryQuery + ProbeVoltageQuery + 'static,
    Arc<Q>: FromRef<St>,
{
    Router::new()
        .route(CLOCK_PATH, get(move || handlers::auth::clock(clock)))
        .route("/api/telemetry", get(handlers::telemetry::snapshot::<Q>))
        .route(
            "/api/events",
            get(move |state: State<Arc<Q>>| async move {
                handlers::events::stream(state, sse_keepalive).await
            }),
        )
        .route("/api/health", get(handlers::health::probe::<Q>))
        .route("/api/probe", get(handlers::probe::voltages::<Q>))
}

pub fn router<Q, L, C, H, P, R, S, G>(
    state: AppState<Q, L, C, H, P, R, S, G>,
    auth: Authenticator,
    clock: DeviceClock,
    sse_keepalive: Duration,
    cors_origin: &'static str,
) -> Router<impl PathRouter>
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
    let lighting = Router::new()
        .route(
            "/override",
            get(handlers::lighting::current::<L>)
                .put(handlers::lighting::set::<L>)
                .delete(handlers::lighting::clear::<L>),
        )
        .route(
            "/palette",
            get(handlers::lighting::palette::<L>).patch(handlers::lighting::patch_palette::<L>),
        )
        .route(
            ("/schedule", parse_path_segment::<u8>()),
            get(handlers::lighting::schedule::<L>),
        )
        .layer(BoxLayer);

    let heaters = Router::new()
        .route(
            "/settings",
            get(handlers::heaters::settings::<H>).patch(handlers::heaters::patch_settings::<H>),
        )
        .route(
            (parse_path_segment::<HeaterId>(), "/override"),
            put(handlers::heaters::set_override::<H>)
                .delete(handlers::heaters::clear_override::<H>),
        )
        .layer(BoxLayer);

    let pumps = Router::new()
        .route(
            "/settings",
            get(handlers::pumps::settings::<P>).patch(handlers::pumps::patch_settings::<P>),
        )
        .route(
            (parse_path_segment::<PumpId>(), "/override"),
            put(handlers::pumps::set_override::<P>).delete(handlers::pumps::clear_override::<P>),
        )
        .route(
            (parse_path_segment::<PumpId>(), "/runtime/reset"),
            post(handlers::pumps::reset_runtime::<P>),
        )
        .route(
            "/top-off",
            post(handlers::pumps::start_top_off::<P>).delete(handlers::pumps::cancel_top_off::<P>),
        )
        .route(
            "/top-off/resume",
            post(handlers::pumps::resume_top_off::<P>),
        )
        .layer(BoxLayer);

    let reservoir = Router::new()
        .route(
            "/settings",
            get(handlers::reservoir::settings::<R>).patch(handlers::reservoir::patch_settings::<R>),
        )
        .route(
            (parse_path_segment::<OverrideTarget>(), "/override"),
            put(handlers::reservoir::set_override::<R>)
                .delete(handlers::reservoir::clear_override::<R>),
        )
        .route(
            (parse_path_segment::<ReservoirChannel>(), "/runtime/reset"),
            post(handlers::reservoir::reset_runtime::<R>),
        )
        .route(
            "/fill",
            post(handlers::reservoir::start_fill::<R>)
                .delete(handlers::reservoir::cancel_fill::<R>),
        )
        .route("/fault", delete(handlers::reservoir::clear_fault::<R>))
        .layer(BoxLayer);

    let co2 = Router::new()
        .route(
            "/settings",
            get(handlers::co2::settings::<G>).patch(handlers::co2::patch_settings::<G>),
        )
        .route(
            "/override",
            put(handlers::co2::set_override::<G>).delete(handlers::co2::clear_override::<G>),
        )
        .route("/lock", put(handlers::co2::set_lock::<G>))
        .route("/ph-latch", delete(handlers::co2::clear_ph_latch::<G>))
        .layer(BoxLayer);

    read_routes::<AppState<Q, L, C, H, P, R, S, G>, Q>(sse_keepalive, clock)
        .route(
            "/api/calibration",
            get(handlers::calibration::current::<C>).patch(handlers::calibration::patch::<C>),
        )
        .route(
            "/api/flood/alarm",
            delete(handlers::pumps::reset_flood::<P>),
        )
        .route(
            "/api/water-change",
            post(handlers::pumps::start_water_change::<P>)
                .delete(handlers::pumps::cancel_water_change::<P>),
        )
        .route(
            "/api/water-change/resume",
            post(handlers::pumps::resume_water_change::<P>),
        )
        .route(
            "/api/full-drain",
            post(handlers::pumps::start_full_drain::<P>)
                .delete(handlers::pumps::cancel_full_drain::<P>),
        )
        .route(
            "/api/full-drain/resume",
            post(handlers::pumps::resume_full_drain::<P>),
        )
        .route(
            "/api/full-drain/state",
            delete(handlers::pumps::clear_drained::<P>),
        )
        .route(
            "/api/full-fill",
            post(handlers::pumps::start_full_fill::<P>)
                .delete(handlers::pumps::cancel_full_fill::<P>),
        )
        .route(
            "/api/full-fill/resume",
            post(handlers::pumps::resume_full_fill::<P>),
        )
        .route("/api/heaters", get(handlers::heaters::status::<H>))
        .route("/api/pumps", get(handlers::pumps::status::<P>))
        .route("/api/reservoir", get(handlers::reservoir::status::<R>))
        .route(
            "/api/sump-light",
            get(handlers::sump_light::status::<S>).put(handlers::sump_light::set::<S>),
        )
        .route("/api/co2", get(handlers::co2::status::<G>))
        .nest("/api/lighting", lighting)
        .nest("/api/heaters", heaters)
        .nest("/api/pumps", pumps)
        .nest("/api/reservoir", reservoir)
        .nest("/api/co2", co2)
        .layer(ApiLayer::new(auth, cors_origin))
        .with_state(state)
}

pub fn debug_router<Q, C, D>(
    state: DebugAppState<Q, C, D>,
    auth: Authenticator,
    clock: DeviceClock,
    sse_keepalive: Duration,
    cors_origin: &'static str,
) -> Router<impl PathRouter>
where
    Q: TelemetryQuery + ProbeVoltageQuery + 'static,
    C: CalibrationControl + 'static,
    D: DebugControl + 'static,
{
    let debug = Router::new()
        .route(
            ("/pumps", parse_path_segment::<PumpId>()),
            put(handlers::debug::set_pump::<D>),
        )
        .route(
            ("/reservoir", parse_path_segment::<ReservoirChannel>()),
            put(handlers::debug::set_reservoir::<D>),
        )
        .route(
            ("/heaters", parse_path_segment::<HeaterId>()),
            put(handlers::debug::set_heater::<D>),
        )
        .route(
            ("/rgbw", parse_path_segment::<RgbwChannel>()),
            put(handlers::debug::set_rgbw::<D>),
        )
        .route("/sump-light", put(handlers::debug::set_sump_light::<D>))
        .route("/co2", put(handlers::debug::set_co2::<D>))
        .route("/all-off", post(handlers::debug::all_off::<D>))
        .route("/interlocks", put(handlers::debug::set_interlocks::<D>))
        .layer(BoxLayer);

    read_routes::<DebugAppState<Q, C, D>, Q>(sse_keepalive, clock)
        .route("/api/calibration", get(handlers::calibration::current::<C>))
        .route("/api/debug", get(handlers::debug::state::<D>))
        .nest("/api/debug", debug)
        .layer(ApiLayer::new(auth, cors_origin))
        .with_state(state)
}
