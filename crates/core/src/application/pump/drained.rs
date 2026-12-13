use super::service::PumpService;
use super::state::State;
use crate::application::drained::DrainedFeed;
use crate::ports::outbound::{Clock, PumpRecord, PumpStore};

pub fn stored_drained(store: &impl PumpStore) -> bool {
    match store.load(PumpRecord::Drained) {
        Ok(None) => false,
        Ok(Some(bytes)) => serde_json::from_slice::<bool>(&bytes).unwrap_or(true),
        Err(_) => true,
    }
}

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub fn system_drained(&self) -> bool {
        self.lock().system_drained
    }

    pub fn drained_feed(&self) -> DrainedFeed {
        self.lock().drained_feed.clone()
    }

    #[cfg(test)]
    pub(super) fn set_drained(&self, on: bool) -> Result<(), &'static str> {
        if !on {
            return self.erase_drained_in(&mut self.lock());
        }
        self.mark_drained(&mut self.lock())
    }

    pub(super) fn mark_drained(&self, state: &mut State) -> Result<(), &'static str> {
        state.set_system_drained(true);
        match self.write(PumpRecord::Drained, &true) {
            Ok(()) => Ok(()),
            Err(reason) => {
                state.pending.drained = true;
                Err(reason)
            }
        }
    }

    pub(super) fn erase_drained_in(&self, state: &mut State) -> Result<(), &'static str> {
        self.erase(PumpRecord::Drained)?;
        state.set_system_drained(false);
        state.pending.drained = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
