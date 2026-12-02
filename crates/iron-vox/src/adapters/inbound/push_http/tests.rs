use super::*;

fn web(endpoint: &str) -> PushSubscription {
    let mut key = vec![4u8];
    key.extend([1u8; 64]);
    PushSubscription::WebPush {
        endpoint: endpoint.into(),
        p256dh: URL_SAFE_NO_PAD.encode(key),
        auth: URL_SAFE_NO_PAD.encode([2u8; 16]),
    }
}

#[test]
fn accepts_known_push_services_only_over_plain_https() {
    assert!(valid(&web("https://fcm.googleapis.com/fcm/send/abc")));
    assert!(valid(&web(
        "https://updates.push.services.mozilla.com/wpush/v2/x"
    )));
    for rejected in [
        "http://fcm.googleapis.com/x",
        "https://fcm.googleapis.com:8443/x",
        "https://user@fcm.googleapis.com/x",
        "https://fcm.googleapis.com.example.org/x",
        "https://192.168.1.1/x",
    ] {
        assert!(!valid(&web(rejected)), "{rejected}");
    }
}

#[test]
fn accepts_only_well_formed_expo_tokens() {
    let token = |value: &str| PushSubscription::MobilePush {
        token: value.into(),
    };
    assert!(valid(&token("ExponentPushToken[ab-C_1]")));
    assert!(valid(&token("ExpoPushToken[abc]")));
    for rejected in ["ExponentPushToken[]", "abc", "ExponentPushToken[a b]"] {
        assert!(!valid(&token(rejected)), "{rejected}");
    }
}
