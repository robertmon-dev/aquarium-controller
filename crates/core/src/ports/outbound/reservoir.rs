use std::sync::Arc;

use crate::domain::reservoir::{BarrelBatch, BarrelHold, ReservoirChannel, ReservoirTelemetry};
use crate::ports::outbound::RecordError;

pub trait ReservoirOutputs {
    fn set(&mut self, channel: ReservoirChannel, on: bool) -> Result<(), &'static str>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservoirRecord {
    Settings,
    Running,
    Last,
    Runtime,
    Fault,
}

impl ReservoirRecord {
    pub const COUNT: usize = 5;

    pub const fn index(self) -> usize {
        match self {
            Self::Settings => 0,
            Self::Running => 1,
            Self::Last => 2,
            Self::Runtime => 3,
            Self::Fault => 4,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Settings => "res_cfg",
            Self::Running => "res_run",
            Self::Last => "res_last",
            Self::Runtime => "res_rt",
            Self::Fault => "res_fault",
        }
    }
}

pub trait ReservoirStore {
    fn load(&self, record: ReservoirRecord) -> Result<Option<Vec<u8>>, RecordError>;
    fn store(&self, record: ReservoirRecord, bytes: &[u8]) -> Result<(), &'static str>;
    fn erase(&self, record: ReservoirRecord) -> Result<(), &'static str>;
}

impl<S: ReservoirStore + ?Sized> ReservoirStore for Arc<S> {
    fn load(&self, record: ReservoirRecord) -> Result<Option<Vec<u8>>, RecordError> {
        self.as_ref().load(record)
    }

    fn store(&self, record: ReservoirRecord, bytes: &[u8]) -> Result<(), &'static str> {
        self.as_ref().store(record, bytes)
    }

    fn erase(&self, record: ReservoirRecord) -> Result<(), &'static str> {
        self.as_ref().erase(record)
    }
}

pub trait ReservoirStatusSource {
    fn reservoir_telemetry(&self) -> ReservoirTelemetry;
}

impl<T: ReservoirStatusSource + ?Sized> ReservoirStatusSource for Arc<T> {
    fn reservoir_telemetry(&self) -> ReservoirTelemetry {
        self.as_ref().reservoir_telemetry()
    }
}

pub trait LeakSource {
    fn leak(&self) -> Option<bool>;
}

impl<T: LeakSource + ?Sized> LeakSource for Arc<T> {
    fn leak(&self) -> Option<bool> {
        self.as_ref().leak()
    }
}

pub trait BarrelHoldSource {
    fn barrel_hold(&self) -> BarrelHold;
}

impl<T: BarrelHoldSource + ?Sized> BarrelHoldSource for Arc<T> {
    fn barrel_hold(&self) -> BarrelHold {
        self.as_ref().barrel_hold()
    }
}

impl<T: BarrelHoldSource> BarrelHoldSource for Option<T> {
    fn barrel_hold(&self) -> BarrelHold {
        self.as_ref()
            .map_or(BarrelHold::None, BarrelHoldSource::barrel_hold)
    }
}

pub trait BarrelOffConfirmation {
    fn inlets_confirmed_off(&self) -> bool;
    fn mixer_confirmed_off(&self) -> bool;
    fn batch(&self) -> BarrelBatch;
}

impl<T: BarrelOffConfirmation + ?Sized> BarrelOffConfirmation for Arc<T> {
    fn inlets_confirmed_off(&self) -> bool {
        self.as_ref().inlets_confirmed_off()
    }

    fn mixer_confirmed_off(&self) -> bool {
        self.as_ref().mixer_confirmed_off()
    }

    fn batch(&self) -> BarrelBatch {
        self.as_ref().batch()
    }
}
