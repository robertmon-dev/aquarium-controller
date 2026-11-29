use crate::domain::co2::{Co2Settings, Co2SettingsPatch};

const DEFAULT: Co2Settings = Co2Settings::DEFAULT;

#[test]
fn defaults_follow_the_spec() {
    assert_eq!(
        DEFAULT,
        Co2Settings {
            open_before_sunrise_min: 60,
            close_before_sunset_min: 60,
            ph_floor: 6.4,
            ph_trip_s: 60,
        }
    );
    assert_eq!(DEFAULT.validate(), Ok(()));
}

#[test]
fn offsets_accept_the_whole_range() {
    for open in [0, 180] {
        for close in [0, 180] {
            let candidate = Co2Settings {
                open_before_sunrise_min: open,
                close_before_sunset_min: close,
                ..DEFAULT
            };
            assert_eq!(candidate.validate(), Ok(()), "open {open}, close {close}");
        }
    }
}

#[test]
fn offsets_above_three_hours_are_rejected() {
    let open = Co2Settings {
        open_before_sunrise_min: 181,
        ..DEFAULT
    };
    let close = Co2Settings {
        close_before_sunset_min: 181,
        ..DEFAULT
    };

    assert!(open.validate().is_err());
    assert!(close.validate().is_err());
}

#[test]
fn the_ph_floor_stays_within_its_range() {
    for floor in [5.5, 6.4, 7.5] {
        let candidate = Co2Settings {
            ph_floor: floor,
            ..DEFAULT
        };
        assert_eq!(candidate.validate(), Ok(()), "rejected floor {floor}");
    }

    for floor in [5.49, 7.51, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let candidate = Co2Settings {
            ph_floor: floor,
            ..DEFAULT
        };
        assert!(candidate.validate().is_err(), "accepted floor {floor}");
    }
}

#[test]
fn the_trip_time_stays_within_its_range() {
    for trip in [10, 600] {
        let candidate = Co2Settings {
            ph_trip_s: trip,
            ..DEFAULT
        };
        assert_eq!(candidate.validate(), Ok(()), "rejected trip {trip}");
    }

    for trip in [0, 9, 601] {
        let candidate = Co2Settings {
            ph_trip_s: trip,
            ..DEFAULT
        };
        assert!(candidate.validate().is_err(), "accepted trip {trip}");
    }
}

#[test]
fn the_widest_offsets_still_leave_a_window_in_every_month() {
    let widest = Co2Settings {
        open_before_sunrise_min: 0,
        close_before_sunset_min: 180,
        ..DEFAULT
    };

    assert!(widest.window_holds_every_month());
}

#[test]
fn a_window_closing_before_it_opens_in_any_month_fails_the_check() {
    let inverted = Co2Settings {
        open_before_sunrise_min: 0,
        close_before_sunset_min: 600,
        ..DEFAULT
    };

    assert!(!inverted.window_holds_every_month());
}

#[test]
fn a_patch_replaces_only_what_it_names() {
    let patch = Co2SettingsPatch {
        ph_floor: Some(6.2),
        ph_trip_s: Some(120),
        ..Co2SettingsPatch::default()
    };

    let merged = patch.merge_onto(DEFAULT);

    assert_eq!(
        merged,
        Co2Settings {
            ph_floor: 6.2,
            ph_trip_s: 120,
            ..DEFAULT
        }
    );
}

#[test]
fn an_empty_patch_keeps_the_base() {
    assert_eq!(Co2SettingsPatch::default().merge_onto(DEFAULT), DEFAULT);
}

#[test]
fn a_patch_parses_from_partial_json() {
    let patch: Co2SettingsPatch =
        serde_json::from_str(r#"{"close_before_sunset_min":90}"#).expect("parses");

    assert_eq!(
        patch,
        Co2SettingsPatch {
            close_before_sunset_min: Some(90),
            ..Co2SettingsPatch::default()
        }
    );
}

#[test]
fn settings_round_trip_through_json() {
    let json = serde_json::to_value(DEFAULT).expect("serializes");

    assert_eq!(json["open_before_sunrise_min"], 60);
    assert_eq!(json["close_before_sunset_min"], 60);
    assert_eq!(json["ph_trip_s"], 60);
    assert_eq!(
        serde_json::from_value::<Co2Settings>(json).expect("deserializes"),
        DEFAULT
    );
}
