use super::service::PumpService;
use crate::ports::outbound::{Clock, PumpRecord, PumpStore};

impl<S: PumpStore, C: Clock> PumpService<S, C> {
    pub fn system_drained(&self) -> bool {
        self.lock().system_drained
    }

    /// Marks the system drained and persists it before returning. A failed
    /// write keeps the flag set in memory and retries on the next flush.
    pub(super) fn set_drained(&self, on: bool) -> Result<(), &'static str> {
        if !on {
            return self.clear_drained();
        }
        let mut state = self.lock();
        state.system_drained = true;
        match self.write(PumpRecord::Drained, &true) {
            Ok(()) => Ok(()),
            Err(reason) => {
                state.pending.drained = true;
                Err(reason)
            }
        }
    }

    /// Clears the flag only once the record is erased, so a failed erase
    /// leaves the system drained.
    pub fn clear_drained(&self) -> Result<(), &'static str> {
        let mut state = self.lock();
        self.erase(PumpRecord::Drained)?;
        state.system_drained = false;
        state.pending.drained = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
