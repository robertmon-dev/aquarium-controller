use std::convert::Infallible;

use picoserve::io::{BaseWrite, Write};

use super::*;

fn heap(len: usize) -> Box<[u8]> {
    vec![0; len].into_boxed_slice()
}

#[test]
fn the_pool_hands_out_each_buffer_once() {
    let pool = ScratchPool::new(2, heap);
    let first = pool.take().expect("first");
    let second = pool.take().expect("second");
    assert!(pool.take().is_none());
    assert_eq!(first.len(), SCRATCH_BYTES);
    pool.give_back(first);
    assert!(pool.take().is_some());
    drop(second);
}

#[test]
fn no_scratch_outside_a_connection() {
    assert!(borrow_scratch().is_none());
}

#[tokio::test]
async fn a_borrowed_buffer_returns_to_the_connection_and_then_to_the_caller() {
    let (reusable, returned) = run_with_scratch(heap(8), async {
        let guard = borrow_scratch().expect("buffer");
        assert_eq!(guard.len(), 8);
        assert!(borrow_scratch().is_none());
        drop(guard);
        borrow_scratch().is_some()
    })
    .await;
    assert!(reusable);
    assert_eq!(returned.map(|buffer| buffer.len()), Some(8));
}

#[tokio::test]
async fn capture_reports_what_was_written() {
    let mut buffer = [0u8; 8];
    let mut capture = CaptureWriter::<Infallible>::new(&mut buffer);
    capture.write_all(b"abc").await.expect("infallible");
    assert_eq!(capture.finish(), Some(3));
    assert_eq!(&buffer[..3], b"abc");
}

#[tokio::test]
async fn capture_flags_an_overflow() {
    let mut buffer = [0u8; 4];
    let mut capture = CaptureWriter::<Infallible>::new(&mut buffer);
    capture.write_all(b"abcdef").await.expect("infallible");
    assert_eq!(capture.finish(), None);
}

#[tokio::test]
async fn formatted_writes_terminate_when_the_buffer_is_full() {
    let mut buffer = [0u8; 8];
    let mut capture = CaptureWriter::<Infallible>::new(&mut buffer);
    let long = "x".repeat(300);
    capture
        .write_fmt(format_args!("{long}"))
        .await
        .expect("infallible");
    assert_eq!(capture.finish(), None);
}
