use std::ops::Deref;
use std::time::Duration;

use tokio::time::Instant;

use crate::domain::storage::RecordFault;
use crate::ports::outbound::RecordError;

const REREAD_EVERY: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecordStatus {
    Stored,
    Unread,
    Damaged,
}

impl RecordStatus {
    pub(crate) fn from_error(error: RecordError) -> Self {
        match error {
            RecordError::Unreadable(_) => Self::Unread,
            RecordError::Damaged(_) => Self::Damaged,
        }
    }

    pub(crate) const fn fault(self) -> Option<RecordFault> {
        match self {
            Self::Stored => None,
            Self::Unread => Some(RecordFault::Unreadable),
            Self::Damaged => Some(RecordFault::Damaged),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum State<T> {
    Stored(T),
    Unread,
    Damaged,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StoredRecord<T> {
    value: T,
    absent: T,
    state: State<T>,
    reread_at: Option<Instant>,
}

impl<T: Clone + PartialEq> StoredRecord<T> {
    pub(crate) fn restore(loaded: Result<Option<T>, RecordError>, absent: T, fallback: T) -> Self {
        let (value, state) = match loaded {
            Ok(Some(stored)) => (stored.clone(), State::Stored(stored)),
            Ok(None) => (absent.clone(), State::Stored(absent.clone())),
            Err(RecordError::Unreadable(_)) => (fallback, State::Unread),
            Err(RecordError::Damaged(_)) => (fallback, State::Damaged),
        };

        Self {
            value,
            absent,
            state,
            reread_at: None,
        }
    }

    pub(crate) fn reread(
        &mut self,
        now: Instant,
        load: impl FnOnce() -> Result<Option<T>, RecordError>,
    ) {
        if self.state != State::Unread || self.reread_at.is_some_and(|at| now < at) {
            return;
        }
        self.reread_at = Some(now + REREAD_EVERY);
        if self.read_back(load, |_, stored| stored).is_ok() {
            tracing::info!("an unreadable settings record was read back");
        }
    }

    pub(crate) fn set(&mut self, value: T) {
        self.value = value;
    }

    pub(crate) fn unsaved(&self) -> bool {
        self.state != State::Stored(self.value.clone())
    }

    pub(crate) fn status(&self) -> RecordStatus {
        match self.state {
            State::Stored(_) => RecordStatus::Stored,
            State::Unread => RecordStatus::Unread,
            State::Damaged => RecordStatus::Damaged,
        }
    }

    pub(crate) fn fault(&self) -> Option<RecordFault> {
        self.status().fault()
    }

    pub(crate) fn read_back(
        &mut self,
        load: impl FnOnce() -> Result<Option<T>, RecordError>,
        merge: impl FnOnce(&T, T) -> T,
    ) -> Result<(), &'static str> {
        if self.state != State::Unread {
            return Ok(());
        }

        match load() {
            Ok(stored) => {
                let stored = stored.unwrap_or_else(|| self.absent.clone());
                self.value = merge(&self.value, stored.clone());
                self.state = State::Stored(stored);
                Ok(())
            }
            Err(RecordError::Damaged(reason)) => {
                tracing::error!(reason, "stored record damaged, the next write replaces it");
                self.state = State::Damaged;
                Ok(())
            }
            Err(RecordError::Unreadable(reason)) => Err(reason),
        }
    }

    pub(crate) fn patch<E: From<&'static str>>(
        &mut self,
        load: impl FnOnce() -> Result<Option<T>, RecordError>,
        change: impl FnOnce(&T) -> T,
        check: impl FnOnce(&T) -> Result<(), E>,
        store: impl FnOnce(&T) -> Result<(), E>,
    ) -> Result<(), E> {
        let read = self.read_back(load, |_, stored| stored);

        let next = change(&self.value);
        check(&next)?;
        read.map_err(E::from)?;
        store(&next)?;
        self.value = next.clone();
        self.state = State::Stored(next);

        Ok(())
    }

    pub(crate) fn write_back<E: From<&'static str>>(
        &mut self,
        load: impl FnOnce() -> Result<Option<T>, RecordError>,
        merge: impl FnOnce(&T, T) -> T,
        store: impl FnOnce(&T) -> Result<(), E>,
        change: impl FnOnce(&T) -> T,
    ) -> Result<(), E> {
        self.read_back(load, merge).map_err(E::from)?;

        let next = change(&self.value);
        store(&next)?;
        self.value = next.clone();
        self.state = State::Stored(next);

        Ok(())
    }
}

impl<T> Deref for StoredRecord<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

#[cfg(test)]
mod tests;
