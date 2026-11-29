use std::sync::Arc;

use super::Co2Service;
use crate::domain::co2::{Co2OverrideState, Co2Settings, Co2SettingsPatch, Co2StatusDto};
use crate::ports::inbound::{Co2Control, Co2LatchError, Co2OverrideError, Co2SettingsError};
use crate::ports::outbound::{Co2Persistence, Co2StatusSource};

impl<P: Co2Persistence> Co2Control for Co2Service<P> {
    fn status(&self) -> Co2StatusDto {
        Self::status(self)
    }

    fn settings(&self) -> Co2Settings {
        Self::settings(self)
    }

    fn apply_settings(&self, patch: Co2SettingsPatch) -> Result<Co2Settings, Co2SettingsError> {
        Self::apply_settings(self, patch)
    }

    fn set_override(
        &self,
        state: Co2OverrideState,
        duration_s: u32,
    ) -> Result<Co2StatusDto, Co2OverrideError> {
        Self::set_override(self, state, duration_s)
    }

    fn clear_override(&self) {
        Self::clear_override(self);
    }

    fn set_lock(&self, locked: bool) -> Result<Co2StatusDto, &'static str> {
        Self::set_lock(self, locked)
    }

    fn clear_ph_latch(&self) -> Result<Co2StatusDto, Co2LatchError> {
        Self::clear_ph_latch(self)
    }
}

impl<P: Co2Persistence> Co2Control for Arc<Co2Service<P>> {
    fn status(&self) -> Co2StatusDto {
        self.as_ref().status()
    }

    fn settings(&self) -> Co2Settings {
        self.as_ref().settings()
    }

    fn apply_settings(&self, patch: Co2SettingsPatch) -> Result<Co2Settings, Co2SettingsError> {
        self.as_ref().apply_settings(patch)
    }

    fn set_override(
        &self,
        state: Co2OverrideState,
        duration_s: u32,
    ) -> Result<Co2StatusDto, Co2OverrideError> {
        self.as_ref().set_override(state, duration_s)
    }

    fn clear_override(&self) {
        self.as_ref().clear_override();
    }

    fn set_lock(&self, locked: bool) -> Result<Co2StatusDto, &'static str> {
        self.as_ref().set_lock(locked)
    }

    fn clear_ph_latch(&self) -> Result<Co2StatusDto, Co2LatchError> {
        self.as_ref().clear_ph_latch()
    }
}

impl<P: Co2Persistence> Co2StatusSource for Co2Service<P> {
    fn co2_status(&self) -> Option<Co2StatusDto> {
        Some(Self::status(self))
    }
}

impl<P: Co2Persistence> Co2StatusSource for Arc<Co2Service<P>> {
    fn co2_status(&self) -> Option<Co2StatusDto> {
        Some(self.as_ref().status())
    }
}
