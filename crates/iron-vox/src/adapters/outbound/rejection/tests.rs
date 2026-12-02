use reqwest::StatusCode;

use super::*;

#[test]
fn only_unfixable_client_errors_are_permanent() {
    for status in [400, 401, 403, 404, 413] {
        let status = StatusCode::from_u16(status).unwrap();
        assert!(matches!(rejected("X", status), DeliveryError::Permanent(_)));
    }
    for status in [408, 429, 500, 503, 302] {
        let status = StatusCode::from_u16(status).unwrap();
        assert!(matches!(rejected("X", status), DeliveryError::Transient(_)));
    }
}
