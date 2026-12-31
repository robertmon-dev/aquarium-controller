mod headers;
mod hex;
mod seal;
mod sign;

pub use headers::{
    format_authorization, format_digest, parse_authorization, parse_digest, Authorization,
};
pub use hex::{decode_hex, encode_hex};
pub use seal::{
    event_aad, open_event, open_frame, open_response, response_aad, response_key, seal_frame,
    ResponseKey, EVENT_AAD_LEN, RESPONSE_AAD_LEN, SEAL_NONCE_LEN, TAG_LEN,
};
pub use sign::{canonical, digest, sign, verify, Request};

pub const SCHEME: &str = "AQ1";
pub const BOOT_LEN: usize = 8;
pub const NONCE_LEN: usize = 16;
