use anyhow::anyhow;

use super::*;

#[test]
fn only_permanent_delivery_errors_skip_retries() {
    assert!(matches!(
        queue_error(DeliveryError::Permanent(anyhow!("rejected"))),
        bullmq::Error::Unrecoverable(reason) if reason == "rejected"
    ));
    assert!(matches!(
        queue_error(DeliveryError::Transient(anyhow!("timeout").context("send"))),
        bullmq::Error::ProcessingError(reason) if reason == "send: timeout"
    ));
}
