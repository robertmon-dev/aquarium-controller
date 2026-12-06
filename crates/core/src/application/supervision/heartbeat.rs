use std::sync::mpsc::SyncSender;

use crate::domain::supervision::LoopName;

#[derive(Clone)]
pub struct Heartbeat {
    name: LoopName,
    sender: SyncSender<LoopName>,
}

impl Heartbeat {
    pub fn new(name: LoopName, sender: SyncSender<LoopName>) -> Self {
        Self { name, sender }
    }

    pub fn beat(&self) {
        let _ = self.sender.try_send(self.name);
    }
}

#[cfg(test)]
pub(crate) struct BeatProbe {
    beats: std::sync::mpsc::Receiver<LoopName>,
    seen: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
impl BeatProbe {
    pub(crate) fn heartbeat(name: LoopName) -> (Heartbeat, Self) {
        let (sender, beats) = std::sync::mpsc::sync_channel(4096);
        let probe = Self {
            beats,
            seen: std::sync::atomic::AtomicUsize::new(0),
        };
        (Heartbeat::new(name, sender), probe)
    }

    pub(crate) fn count(&self) -> usize {
        let fresh = self.beats.try_iter().count();
        self.seen
            .fetch_add(fresh, std::sync::atomic::Ordering::Relaxed)
            + fresh
    }
}

#[cfg(test)]
mod tests;
