use crate::domain::lighting::{
    LightingOverride, LightingPalette, LightingPalettePatch, LightingTarget,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightingPaletteError {
    Invalid(&'static str),
    NotPersisted(&'static str),
}

impl From<&'static str> for LightingPaletteError {
    fn from(reason: &'static str) -> Self {
        Self::NotPersisted(reason)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightingOverrideError {
    ControlStopped,
}

pub trait LightingControl {
    fn set_override(
        &self,
        target: LightingTarget,
        duration_s: Option<u32>,
    ) -> Result<(), LightingOverrideError>;
    fn clear_override(&self);
    fn current_override(&self) -> Option<LightingOverride>;
    fn palette(&self) -> LightingPalette;
    fn apply_palette(
        &self,
        patch: LightingPalettePatch,
    ) -> Result<LightingPalette, LightingPaletteError>;
}
