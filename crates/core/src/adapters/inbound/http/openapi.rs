#[allow(dead_code)]
mod calibration;
#[allow(dead_code)]
mod co2;
#[allow(dead_code)]
mod debug;
#[allow(dead_code)]
mod heaters;
#[allow(dead_code)]
mod lighting;
#[allow(dead_code)]
mod pumps;
#[allow(dead_code)]
mod reservoir;
#[allow(dead_code)]
mod system;
#[allow(dead_code)]
mod telemetry;

use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::openapi::{ContentBuilder, ObjectBuilder, ResponseBuilder, Type};
use utoipa::{Modify, OpenApi};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Aquarium controller API",
        description = "HTTP API of the aquarium controller. Every route except `/api/auth/clock` needs an `AQ1` signature in `Authorization` plus `Content-Digest` (see the README). Bodies of signed responses are encrypted; the schemas below describe the decrypted plaintext. Error bodies are plain text."
    ),
    servers((
        url = "http://{device}",
        description = "The controller on the local network",
        variables(("device" = (default = "192.168.1.50", description = "Address of the controller, with :port when it is not 80")))
    )),
    security(("aq1" = [])),
    tags(
        (name = "system", description = "Device health"),
        (name = "telemetry", description = "Telemetry snapshot and its live stream"),
        (name = "calibration", description = "pH and TDS calibration and raw probe voltages"),
        (name = "lighting", description = "Main light overrides, palette and schedule, and the sump light"),
        (name = "heaters", description = "Heater status, thermostat settings and overrides"),
        (name = "pumps", description = "Pump channels, settings, overrides, top-off, water change and the flood lockout"),
        (name = "reservoir", description = "Makeup barrel status, settings, overrides, fill and fault"),
        (name = "co2", description = "CO2 valve status, settings, override, manual lock and pH latch"),
        (name = "debug", description = "Manual output control; only in firmware built in Debug mode")
    ),
    paths(
        system::get_clock,
        system::get_health,
        telemetry::get_telemetry,
        telemetry::stream_events,
        calibration::get_calibration,
        calibration::patch_calibration,
        calibration::get_probe_voltages,
        lighting::get_lighting_override,
        lighting::set_lighting_override,
        lighting::clear_lighting_override,
        lighting::get_lighting_palette,
        lighting::patch_lighting_palette,
        lighting::get_lighting_schedule,
        lighting::get_sump_light,
        lighting::set_sump_light,
        heaters::get_heaters,
        heaters::get_heater_settings,
        heaters::patch_heater_settings,
        heaters::set_heater_override,
        heaters::clear_heater_override,
        pumps::get_pumps,
        pumps::get_pump_settings,
        pumps::patch_pump_settings,
        pumps::set_pump_override,
        pumps::clear_pump_override,
        pumps::reset_pump_runtime,
        pumps::start_top_off,
        pumps::resume_top_off,
        pumps::cancel_top_off,
        pumps::start_water_change,
        pumps::resume_water_change,
        pumps::cancel_water_change,
        pumps::start_full_drain,
        pumps::resume_full_drain,
        pumps::cancel_full_drain,
        pumps::clear_drained,
        pumps::start_full_fill,
        pumps::resume_full_fill,
        pumps::cancel_full_fill,
        pumps::reset_flood_alarm,
        reservoir::get_reservoir,
        reservoir::get_reservoir_settings,
        reservoir::patch_reservoir_settings,
        reservoir::set_reservoir_override,
        reservoir::clear_reservoir_override,
        reservoir::reset_reservoir_runtime,
        reservoir::start_fill,
        reservoir::cancel_fill,
        reservoir::clear_reservoir_fault,
        co2::get_co2,
        co2::get_co2_settings,
        co2::patch_co2_settings,
        co2::set_co2_override,
        co2::clear_co2_override,
        co2::set_co2_lock,
        co2::clear_co2_ph_latch,
        debug::get_debug,
        debug::set_debug_pump,
        debug::set_debug_reservoir,
        debug::set_debug_heater,
        debug::set_debug_rgbw,
        debug::set_debug_sump_light,
        debug::set_debug_co2,
        debug::debug_all_off,
        debug::set_debug_interlocks
    ),
    components(schemas(
        crate::adapters::inbound::http::clock::ClockDto,
        crate::domain::heater::HeaterId,
        crate::domain::lighting::RgbwChannel,
        crate::domain::pump::PumpId,
        pumps::OverridablePump,
        crate::domain::reservoir::OverrideTarget,
        crate::domain::reservoir::ReservoirChannel,
        crate::domain::reservoir::ReservoirChannelStatus
    )),
    modifiers(&TokenAuth)
)]
struct ApiDoc;

struct TokenAuth;

impl Modify for TokenAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "aq1",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::with_description(
                "Authorization",
                "AQ1 boot=<hex>, ts=<s>, nonce=<hex>, sig=<hex>: HMAC-SHA256 over the request, see the README",
            ))),
        );

        let unauthorized = ResponseBuilder::new()
            .description("Missing, wrong, replayed or stale signature")
            .content(
                "text/plain",
                ContentBuilder::new()
                    .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
                    .build(),
            )
            .build();

        for (path, item) in openapi.paths.paths.iter_mut() {
            if path == "/api/auth/clock" {
                continue;
            }
            let operations = [
                &mut item.get,
                &mut item.put,
                &mut item.post,
                &mut item.patch,
                &mut item.delete,
            ];
            for operation in operations.into_iter().flatten() {
                operation
                    .responses
                    .responses
                    .insert("401".to_owned(), unauthorized.clone().into());
            }
        }
    }
}

pub fn document() -> utoipa::openapi::OpenApi {
    ApiDoc::openapi()
}

pub fn json() -> String {
    let mut json = document()
        .to_pretty_json()
        .expect("the OpenAPI document serializes");
    json.push('\n');
    json
}
