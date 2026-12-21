use super::*;

fn cache() -> NonceCache {
    NonceCache::new(vec![0; BYTES].into_boxed_slice())
}

fn nonce(seed: u32) -> [u8; NONCE_LEN] {
    let mut nonce = [0; NONCE_LEN];
    nonce[..4].copy_from_slice(&seed.to_be_bytes());
    nonce
}

#[test]
fn a_new_nonce_is_accepted_once() {
    let mut cache = cache();
    assert_eq!(cache.insert(&nonce(1), 10), Ok(()));
    assert_eq!(cache.insert(&nonce(1), 11), Err(NonceRejection::Replayed));
    assert_eq!(cache.insert(&nonce(2), 11), Ok(()));
}

#[test]
fn a_nonce_is_forgotten_once_no_signature_carrying_it_can_be_fresh() {
    let mut cache = cache();
    cache.insert(&nonce(1), 10).expect("first use");
    assert_eq!(
        cache.insert(&nonce(1), 10 + RETAIN_S),
        Err(NonceRejection::Replayed)
    );
    assert_eq!(cache.insert(&nonce(1), 11 + RETAIN_S), Ok(()));
}

#[test]
fn a_full_cache_refuses_until_entries_expire() {
    let mut cache = cache();
    for seed in 0..CAPACITY as u32 {
        cache.insert(&nonce(seed), 5).expect("room");
    }
    assert_eq!(cache.insert(&nonce(u32::MAX), 5), Err(NonceRejection::Full));
    assert_eq!(cache.insert(&nonce(u32::MAX), 6 + RETAIN_S), Ok(()));
}

#[test]
fn a_zeroed_buffer_starts_empty() {
    let mut cache = cache();
    assert_eq!(cache.insert(&[0; NONCE_LEN], 0), Ok(()));
}
