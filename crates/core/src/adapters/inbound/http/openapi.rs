#[allow(dead_code)]
mod calibration;
#[allow(dead_code)]
mod heaters;
#[allow(dead_code)]
mod lighting;
#[allow(dead_code)]
mod pumps;
#[allow(dead_code)]
mod system;
#[allow(dead_code)]
mod telemetry;

use utoipa::openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::openapi::{ContentBuilder, ObjectBuilder, ResponseBuilder, Type};
use utoipa::{Modify, OpenApi};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Aquarium controller API",
        description = "HTTP API of the aquarium controller. Every route needs `Authorization: Bearer <API_TOKEN>`; `/api/events` also accepts `?token=`. Error bodies are plain text."
    ),
    servers((
        url = "http://{device}",
        description = "The controller on the local network",
        variables(("device" = (default = "192.168.1.50", description = "Address of the controller, with :port when it is not 80")))
    )),
    security(("bearer" = [])),
    tags(
        (name = "system", description = "Device health"),
        (name = "telemetry", description = "Telemetry snapshot and its live stream"),
        (name = "calibration", description = "pH and TDS calibration and raw probe voltages"),
        (name = "lighting", description = "Main light overrides, palette and schedule, and the sump light"),
        (name = "heaters", description = "Heater status, thermostat settings and overrides"),
        (name = "pumps", description = "Pump channels, settings, overrides, top-off, water change and the flood lockout"),
        (name = "reservoir", description = "Makeup barrel status, settings, overrides, fill and fault"),
        (name = "co2", description = "CO2 valve status, settings, override, manual lock and pH latch")
    ),
    paths(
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
        pumps::reset_flood_alarm
    ),
    components(schemas(
        crate::domain::heater::HeaterId,
        crate::domain::pump::PumpId,
        pumps::OverridablePump
    )),
    modifiers(&TokenAuth)
)]
struct ApiDoc;

struct TokenAuth;

impl Modify for TokenAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer",
            SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
        );
        components.add_security_scheme(
            "token",
            SecurityScheme::ApiKey(ApiKey::Query(ApiKeyValue::new("token"))),
        );

        let unauthorized = ResponseBuilder::new()
            .description("Missing or wrong token")
            .content(
                "text/plain",
                ContentBuilder::new()
                    .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
                    .build(),
            )
            .build();

        for item in openapi.paths.paths.values_mut() {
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
