use request_signing::{ResponseKey, NONCE_LEN};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Control,
    Read,
}

#[derive(Debug, Clone, Copy)]
pub struct VerifiedRequest {
    pub scope: Scope,
    pub nonce: [u8; NONCE_LEN],
    pub digest: [u8; 32],
    pub response_key: ResponseKey,
    pub fill_random: fn(&mut [u8]),
}

tokio::task_local! {
    pub static VERIFIED: VerifiedRequest;
}

pub fn verified() -> Option<VerifiedRequest> {
    VERIFIED.try_with(|request| *request).ok()
}
