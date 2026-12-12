use super::service::PumpService;
use super::state::State;
use crate::ports::outbound::{Clock, PumpRecord, PumpStore};

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub fn system_drained(&self) -> bool {
        self.lock().system_drained
    }

    #[cfg(test)]
    pub(super) fn set_drained(&self, on: bool) -> Result<(), &'static str> {
        if !on {
            return self.erase_drained_in(&mut self.lock());
        }
        self.mark_drained(&mut self.lock())
    }

    pub(super) fn mark_drained(&self, state: &mut State) -> Result<(), &'static str> {
        state.system_drained = true;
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
        state.system_drained = false;
        state.pending.drained = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
