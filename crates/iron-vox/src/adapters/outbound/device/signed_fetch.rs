mod fake;

use reqwest::Url;

use self::fake::{controller, Behaviour, Fake, Seen, BOOT_A, BOOT_B, KEY, NOW_A, NOW_B};
use super::tests::payload;
use super::Device;
use crate::ports::DeviceFeed;

fn device(endpoint: Url) -> Device {
    Device::new(reqwest::Client::new(), endpoint, KEY.to_owned())
}

async fn failure(endpoint: Url) -> String {
    match device(endpoint).fetch().await {
        Err(error) => error.to_string(),
        Ok(_) => panic!("the poll should have failed"),
    }
}

fn clean(fake: &Fake) -> Seen {
    let seen = fake.seen();
    assert!(
        seen.violations.is_empty(),
        "protocol violations: {:?}",
        seen.violations
    );
    seen
}

#[tokio::test]
async fn a_signed_poll_decrypts_the_snapshot() {
    let (endpoint, fake) = controller(Behaviour::Healthy).await;
    let snapshot = device(endpoint).fetch().await.expect("snapshot");
    assert_eq!(snapshot.payload, payload(false, None));
    let seen = clean(&fake);
    assert_eq!(seen.calls(), (1, 1));
    assert_eq!(seen.signed[0].0, BOOT_A);
    assert!((NOW_A..=NOW_A + 5).contains(&seen.signed[0].1));
}

#[tokio::test]
async fn the_clock_is_learned_once_and_reused() {
    let (endpoint, fake) = controller(Behaviour::Healthy).await;
    let device = device(endpoint);
    device.fetch().await.expect("first");
    device.fetch().await.expect("second");
    let seen = clean(&fake);
    assert_eq!(seen.calls(), (2, 1));
    assert_ne!(seen.nonces[0], seen.nonces[1]);
}

#[tokio::test]
async fn a_query_in_the_endpoint_is_part_of_the_signed_target() {
    let (mut endpoint, fake) = controller(Behaviour::Healthy).await;
    endpoint.set_query(Some("probe=1&unit=c"));
    device(endpoint).fetch().await.expect("snapshot");
    let seen = clean(&fake);
    assert_eq!(seen.targets, ["/api/telemetry?probe=1&unit=c"]);
}

#[tokio::test]
async fn a_sealed_stale_answer_refreshes_the_clock_and_retries_once() {
    let (endpoint, fake) = controller(Behaviour::StaleOnce).await;
    device(endpoint)
        .fetch()
        .await
        .expect("snapshot after retry");
    assert_eq!(clean(&fake).calls(), (2, 2));
}

#[tokio::test]
async fn a_rebooted_controller_is_followed_to_its_new_boot() {
    let (endpoint, fake) = controller(Behaviour::Rebooted).await;
    device(endpoint)
        .fetch()
        .await
        .expect("snapshot after reboot");
    let seen = clean(&fake);
    assert_eq!(seen.calls(), (2, 2));
    assert_eq!(seen.signed[0].0, BOOT_A);
    let (boot, ts) = seen.signed[1];
    assert_eq!(boot, BOOT_B);
    assert!((NOW_B..=NOW_B + 5).contains(&ts), "ts {ts}");
    assert_ne!(seen.nonces[0], seen.nonces[1]);
}

#[tokio::test]
async fn a_clock_that_stays_stale_is_an_error_after_one_retry() {
    let (endpoint, fake) = controller(Behaviour::StaleAlways).await;
    let error = failure(endpoint).await;
    assert!(error.contains("stale"), "{error}");
    assert_eq!(clean(&fake).calls(), (2, 2));
}

#[tokio::test]
async fn a_sealed_replay_is_an_error_without_a_retry() {
    let (endpoint, fake) = controller(Behaviour::Replayed).await;
    let error = failure(endpoint).await;
    assert!(
        error.contains("401") && error.contains("replayed"),
        "{error}"
    );
    assert_eq!(clean(&fake).calls(), (1, 1));
}

#[tokio::test]
async fn a_plain_unauthorized_names_the_token_setting_and_is_not_retried() {
    let (endpoint, fake) = controller(Behaviour::PlainUnauthorized).await;
    let error = failure(endpoint).await;
    assert!(error.contains("rejected"), "{error}");
    assert!(error.contains("DEVICE_READ_TOKEN"), "{error}");
    assert_eq!(clean(&fake).calls(), (1, 1));
}

#[tokio::test]
async fn an_unsealed_answer_is_never_taken_as_telemetry() {
    let (endpoint, _) = controller(Behaviour::PlainTelemetry).await;
    let error = failure(endpoint).await;
    assert!(error.contains("did not decrypt"), "{error}");
}

#[tokio::test]
async fn an_answer_sealed_with_another_key_is_rejected() {
    let (endpoint, _) = controller(Behaviour::SealedWithAnotherKey).await;
    let error = failure(endpoint).await;
    assert!(error.contains("did not decrypt"), "{error}");
}

#[tokio::test]
async fn an_oversized_answer_is_refused() {
    let (endpoint, _) = controller(Behaviour::Oversized).await;
    let error = failure(endpoint).await;
    assert!(error.contains("exceeds"), "{error}");
}

#[tokio::test]
async fn a_sealed_error_carries_its_status_and_a_capped_printable_reason() {
    let (endpoint, fake) = controller(Behaviour::Forbidden).await;
    let error = failure(endpoint).await;
    clean(&fake);
    assert!(error.contains("403"), "{error}");
    let (_, reason) = error.split_once(": ").expect("a reason");
    assert!(reason.starts_with("forbidden a"), "{reason}");
    assert_eq!(reason.chars().count(), 64);
    assert!(!error.contains('\u{7}'));
}

#[tokio::test]
async fn a_failing_clock_endpoint_is_an_error() {
    let (endpoint, fake) = controller(Behaviour::ClockError).await;
    let error = failure(endpoint).await;
    assert!(error.contains("clock") && error.contains("500"), "{error}");
    assert_eq!(clean(&fake).calls(), (0, 1));
}

#[tokio::test]
async fn a_clock_with_a_bad_boot_id_is_an_error() {
    let (endpoint, fake) = controller(Behaviour::BadBootHex).await;
    let error = failure(endpoint).await;
    assert!(error.contains("boot id"), "{error}");
    assert_eq!(clean(&fake).calls(), (0, 1));
}

#[tokio::test]
async fn a_sealed_body_that_is_not_json_is_an_error() {
    let (endpoint, fake) = controller(Behaviour::NotJson).await;
    let error = failure(endpoint).await;
    clean(&fake);
    assert!(error.contains("unreadable controller telemetry"), "{error}");
}
