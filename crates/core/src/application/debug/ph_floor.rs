use crate::domain::co2::Co2Settings;
use crate::ports::outbound::Co2Persistence;

pub fn stored_ph_floor<P: Co2Persistence>(persistence: &P, defaults: Co2Settings) -> f32 {
    match persistence.load_settings() {
        Ok(Some(settings)) if settings.validate().is_ok() => settings.ph_floor,
        Ok(Some(_)) => {
            tracing::warn!("stored CO2 settings are invalid, debug uses the default pH floor");
            defaults.ph_floor
        }
        Ok(None) => defaults.ph_floor,
        Err(error) => {
            tracing::error!(
                reason = error.reason(),
                "CO2 settings unreadable, debug uses the default pH floor"
            );
            defaults.ph_floor
        }
    }
}
