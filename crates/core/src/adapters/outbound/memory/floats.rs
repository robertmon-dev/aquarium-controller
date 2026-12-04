use std::sync::{Arc, Mutex};

use tokio::sync::watch;
use tokio::time::Instant;

use crate::domain::floats::FloatSnapshot;
use crate::domain::water::ExpanderStatus;
use crate::ports::outbound::{FloatSample, FloatSink, FloatSource};

pub struct InMemoryFloatStore {
    tx: watch::Sender<Option<FloatSample>>,
    expander: Mutex<Option<ExpanderStatus>>,
}

impl InMemoryFloatStore {
    pub fn new() -> Self {
        Self {
            tx: watch::channel(None).0,
            expander: Mutex::new(None),
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<FloatSample>> {
        self.tx.subscribe()
    }
}

impl Default for InMemoryFloatStore {
    fn default() -> Self {
        Self::new()
    }
}

impl FloatSink for Arc<InMemoryFloatStore> {
    fn publish(&self, floats: FloatSnapshot) {
        self.tx.send_replace(Some(FloatSample {
            floats,
            measured_at: Instant::now(),
        }));
    }

    fn report_expander(&self, status: ExpanderStatus) {
        *self.expander.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
    }
}

impl FloatSource for InMemoryFloatStore {
    fn floats(&self) -> Option<FloatSample> {
        *self.tx.borrow()
    }

    fn expander(&self) -> Option<ExpanderStatus> {
        *self.expander.lock().unwrap_or_else(|e| e.into_inner())
    }
}
