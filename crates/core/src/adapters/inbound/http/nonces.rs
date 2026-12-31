use request_signing::NONCE_LEN;

use crate::adapters::inbound::http::clock::WINDOW_S;

pub const CAPACITY: usize = 512;
const ENTRY_LEN: usize = NONCE_LEN + 4;
pub const BYTES: usize = CAPACITY * ENTRY_LEN;
const RETAIN_S: u32 = 2 * WINDOW_S;
const EMPTY: u32 = u32::MAX;

#[derive(Debug, PartialEq, Eq)]
pub enum NonceRejection {
    Replayed,
    Full,
}

pub struct NonceCache {
    entries: Box<[u8]>,
}

impl NonceCache {
    pub fn new(mut storage: Box<[u8]>) -> Self {
        assert_eq!(
            storage.len(),
            BYTES,
            "nonce cache storage has the wrong size"
        );
        for entry in storage.chunks_exact_mut(ENTRY_LEN) {
            entry[NONCE_LEN..].copy_from_slice(&EMPTY.to_be_bytes());
        }
        Self { entries: storage }
    }

    pub fn insert(&mut self, nonce: &[u8; NONCE_LEN], now: u32) -> Result<(), NonceRejection> {
        let mut free = None;
        for (index, entry) in self.entries.chunks_exact(ENTRY_LEN).enumerate() {
            let (seen, at) = entry.split_at(NONCE_LEN);
            let at = u32::from_be_bytes(at.try_into().expect("four bytes"));
            let live = at != EMPTY && now.saturating_sub(at) <= RETAIN_S;
            if live && seen == nonce {
                return Err(NonceRejection::Replayed);
            }
            if !live && free.is_none() {
                free = Some(index);
            }
        }
        let index = free.ok_or(NonceRejection::Full)?;
        let entry = &mut self.entries[index * ENTRY_LEN..(index + 1) * ENTRY_LEN];
        entry[..NONCE_LEN].copy_from_slice(nonce);
        entry[NONCE_LEN..].copy_from_slice(&now.to_be_bytes());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
