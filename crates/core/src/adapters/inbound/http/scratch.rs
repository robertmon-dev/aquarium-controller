use std::cell::Cell;
use std::future::Future;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::sync::Mutex;

use picoserve::io::{BaseWrite, Error, ErrorType, Write};
use picoserve::mem::{BorrowedBuffer, BorrowedCursor};

pub const SCRATCH_BYTES: usize = 16 * 1024;

type Slot = Rc<Cell<Option<Box<[u8]>>>>;

tokio::task_local! {
    static SCRATCH: Slot;
}

pub struct ScratchPool {
    free: Mutex<Vec<Box<[u8]>>>,
}

impl ScratchPool {
    pub fn new(count: usize, allocate: fn(usize) -> Box<[u8]>) -> Self {
        Self {
            free: Mutex::new((0..count).map(|_| allocate(SCRATCH_BYTES)).collect()),
        }
    }

    pub fn take(&self) -> Option<Box<[u8]>> {
        self.free.lock().ok()?.pop()
    }

    pub fn give_back(&self, buffer: Box<[u8]>) {
        if let Ok(mut free) = self.free.lock() {
            free.push(buffer);
        }
    }
}

pub async fn run_with_scratch<F: Future>(
    buffer: Box<[u8]>,
    run: F,
) -> (F::Output, Option<Box<[u8]>>) {
    let slot: Slot = Rc::new(Cell::new(Some(buffer)));
    let output = SCRATCH.scope(Rc::clone(&slot), run).await;
    (output, slot.take())
}

pub fn borrow_scratch() -> Option<ScratchGuard> {
    SCRATCH
        .try_with(|slot| {
            slot.take().map(|buffer| ScratchGuard {
                slot: Rc::clone(slot),
                buffer: Some(buffer),
            })
        })
        .ok()
        .flatten()
}

pub struct ScratchGuard {
    slot: Slot,
    buffer: Option<Box<[u8]>>,
}

impl Deref for ScratchGuard {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.buffer.as_deref().unwrap_or_default()
    }
}

impl DerefMut for ScratchGuard {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.buffer.as_deref_mut().unwrap_or_default()
    }
}

impl Drop for ScratchGuard {
    fn drop(&mut self) {
        self.slot.set(self.buffer.take());
    }
}

pub struct CaptureWriter<'a, E> {
    buffer: &'a mut [u8],
    len: usize,
    overflowed: bool,
    error: PhantomData<E>,
}

impl<'a, E> CaptureWriter<'a, E> {
    pub fn new(buffer: &'a mut [u8]) -> Self {
        Self {
            buffer,
            len: 0,
            overflowed: false,
            error: PhantomData,
        }
    }

    pub fn finish(self) -> Option<usize> {
        (!self.overflowed).then_some(self.len)
    }
}

impl<E: Error> ErrorType for CaptureWriter<'_, E> {
    type Error = E;
}

impl<E: Error> BaseWrite for CaptureWriter<'_, E> {
    async fn write(&mut self, data: &[u8]) -> Result<usize, E> {
        let taken = data.len().min(self.buffer.len() - self.len);
        self.buffer[self.len..self.len + taken].copy_from_slice(&data[..taken]);
        self.len += taken;
        if taken < data.len() {
            self.overflowed = true;
        }
        Ok(data.len())
    }

    async fn flush(&mut self) -> Result<(), E> {
        Ok(())
    }
}

impl<E: Error> Write for CaptureWriter<'_, E> {
    async fn write_with<F: FnOnce(BorrowedCursor<'_>) -> R, R>(&mut self, f: F) -> Result<R, E> {
        if self.len == self.buffer.len() {
            self.overflowed = true;
            let mut sink = [0u8; 64];
            return Ok(f(BorrowedBuffer::new(&mut sink).unfilled()));
        }
        let mut window = BorrowedBuffer::new(&mut self.buffer[self.len..]);
        let output = f(window.unfilled());
        self.len += window.len();
        Ok(output)
    }
}

#[cfg(test)]
mod tests;
