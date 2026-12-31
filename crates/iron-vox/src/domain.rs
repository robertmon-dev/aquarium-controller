mod alarms;
mod boot;
mod incident;
mod monitor;
mod notice;
mod subject;

pub use alarms::{AlarmLimits, Alarms};
pub use boot::Boot;
pub use incident::{
    Effect, IncidentKey, IncidentKind, LastReading, Occurrence, OpenIncident, Severity,
};
pub use monitor::{Monitor, Thresholds};
pub use notice::{Alert, Notice, Topic};
pub use subject::Subject;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Telemetry {
    Fresh { uptime_s: u64 },
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub notice: Notice,
    pub subject: Option<Subject>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flood {
    pub under_reservoir: bool,
    pub under_sump: bool,
    pub unlocated: bool,
    pub latched: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vitals {
    pub flood: Flood,
    pub tank_c: Option<f32>,
    pub sump_c: Option<f32>,
    pub ph_latched: bool,
    pub faults: Vec<Fault>,
    pub debug: bool,
}

#[derive(Clone)]
pub struct Reading {
    pub telemetry: Telemetry,
    pub vitals: Option<Vitals>,
    pub boot: Option<Boot>,
}

impl From<Telemetry> for Reading {
    fn from(telemetry: Telemetry) -> Self {
        Self {
            telemetry,
            vitals: None,
            boot: None,
        }
    }
}

#[cfg(test)]
mod tests;
