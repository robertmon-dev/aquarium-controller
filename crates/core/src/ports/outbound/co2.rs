use crate::domain::co2::{Co2Lockout, Co2Settings, Co2StatusDto};

pub trait Co2Valve {
    fn set(&mut self, open: bool) -> Result<(), &'static str>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Co2RecordError {
    Unreadable(&'static str),
    Damaged(&'static str),
}

pub trait Co2Persistence {
    fn load_settings(&self) -> Result<Option<Co2Settings>, &'static str>;
    fn store_settings(&self, value: &Co2Settings) -> Result<(), &'static str>;
    fn load_lockout(&self) -> Result<Option<Co2Lockout>, Co2RecordError>;
    fn store_lockout(&self, value: &Co2Lockout) -> Result<(), &'static str>;
}

pub trait Co2StatusSource {
    fn co2_status(&self) -> Option<Co2StatusDto>;
}

impl<T: Co2StatusSource> Co2StatusSource for Option<T> {
    fn co2_status(&self) -> Option<Co2StatusDto> {
        self.as_ref().and_then(T::co2_status)
    }
}
