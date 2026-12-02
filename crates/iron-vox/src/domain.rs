mod alarms;
mod monitor;
mod notice;

pub use alarms::{AlarmLimits, Alarms};
pub use monitor::{Monitor, Thresholds};
pub use notice::{Alert, Notice, Topic};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Telemetry {
    Fresh { uptime_s: u64 },
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    pub leak: bool,
    pub tank_c: Option<f32>,
    pub sump_c: Option<f32>,
    pub ph_latched: bool,
}

#[derive(Clone, Copy)]
pub struct Reading {
    pub telemetry: Telemetry,
    pub vitals: Option<Vitals>,
}

impl From<Telemetry> for Reading {
    fn from(telemetry: Telemetry) -> Self {
        Self {
            telemetry,
            vitals: None,
        }
    }
}

#[cfg(test)]
mod tests;
