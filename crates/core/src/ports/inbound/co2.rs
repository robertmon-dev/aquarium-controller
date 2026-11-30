use crate::domain::co2::{
    Co2OverrideState, Co2Reason, Co2Settings, Co2SettingsPatch, Co2StatusDto,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Co2SettingsError {
    Invalid(&'static str),
    NotPersisted(&'static str),
}

impl From<&'static str> for Co2SettingsError {
    fn from(reason: &'static str) -> Self {
        Self::NotPersisted(reason)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Co2OverrideError {
    Invalid(&'static str),
    Blocked(Co2Reason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Co2LatchError {
    Blocked(Co2Reason),
    NotPersisted(&'static str),
}

pub trait Co2Control {
    fn status(&self) -> Co2StatusDto;
    fn settings(&self) -> Co2Settings;
    fn apply_settings(&self, patch: Co2SettingsPatch) -> Result<Co2Settings, Co2SettingsError>;
    fn set_override(
        &self,
        state: Co2OverrideState,
        duration_s: u32,
    ) -> Result<Co2StatusDto, Co2OverrideError>;
    fn clear_override(&self);
    fn set_lock(&self, locked: bool) -> Result<Co2StatusDto, &'static str>;
    fn clear_ph_latch(&self) -> Result<Co2StatusDto, Co2LatchError>;
}
