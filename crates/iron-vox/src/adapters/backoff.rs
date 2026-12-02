use std::ops::RangeInclusive;
use std::sync::Arc;

use bullmq::BackoffStrategyFn;

pub const NAME: &str = "jittered";
const BASE_MS: u64 = 5_000;
const MAX_DOUBLINGS: u32 = 20;

pub fn jittered_delay(attempt: u32, pick: impl FnOnce(RangeInclusive<u64>) -> u64) -> u64 {
    let full = BASE_MS << attempt.saturating_sub(1).min(MAX_DOUBLINGS);
    pick(full / 2..=full)
}

pub fn strategy() -> BackoffStrategyFn {
    Arc::new(|attempt: u32, _: &str, _: &str, _: &serde_json::Value| {
        let delay = jittered_delay(attempt, fastrand::u64) as i64;
        Box::pin(async move { delay })
    })
}

#[cfg(test)]
mod tests;
