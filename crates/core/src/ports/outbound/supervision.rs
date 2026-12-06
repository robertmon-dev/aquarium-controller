use crate::domain::pump::Supervision;
use crate::domain::supervision::LoopName;

pub trait WatchdogFeed {
    fn feed(&mut self) -> Result<(), String>;
}

pub trait StallRecord {
    fn save(&mut self, name: LoopName);
    fn clear(&mut self);
}

pub trait Supervised {
    fn set_supervision(&self, supervision: Supervision);
}
