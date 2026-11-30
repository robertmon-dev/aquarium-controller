use std::sync::Arc;

use crate::domain::storage::StorageFault;

pub trait StorageFaultSource {
    fn storage_faults(&self) -> Vec<StorageFault>;
}

impl<T: StorageFaultSource + ?Sized> StorageFaultSource for Arc<T> {
    fn storage_faults(&self) -> Vec<StorageFault> {
        self.as_ref().storage_faults()
    }
}
