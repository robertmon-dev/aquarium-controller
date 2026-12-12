use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct DrainedFeed(Arc<AtomicBool>);

impl DrainedFeed {
    pub fn set(&self, drained: bool) {
        self.0.store(drained, Ordering::SeqCst);
    }

    pub fn get(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
