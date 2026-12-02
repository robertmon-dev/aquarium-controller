use anyhow::anyhow;
use reqwest::StatusCode;

use crate::ports::DeliveryError;

pub fn rejected(provider: &str, status: StatusCode) -> DeliveryError {
    let error = anyhow!("{provider} returned HTTP {status}");
    let retryable = matches!(
        status,
        StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
    );
    if status.is_client_error() && !retryable {
        DeliveryError::Permanent(error)
    } else {
        DeliveryError::Transient(error)
    }
}

#[cfg(test)]
mod tests;
