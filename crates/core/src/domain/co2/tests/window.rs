use crate::domain::co2::{window, Co2Settings, Co2Window, MAX_OFFSET_MIN};
use crate::domain::lighting::LightingSchedule;

const JUNE: u8 = 6;
const DECEMBER: u8 = 12;

fn offsets(open_before_sunrise_min: u16, close_before_sunset_min: u16) -> Co2Settings {
    Co2Settings {
        open_before_sunrise_min,
        close_before_sunset_min,
        ..Co2Settings::DEFAULT
    }
}

#[test]
fn the_window_shifts_the_solar_bounds_by_the_offsets() {
    assert_eq!(
        window(JUNE, &Co2Settings::DEFAULT),
        Co2Window {
            opens_at_min: 4 * 60 + 30 - 60,
            closes_at_min: 20 * 60 + 50 - 60,
        }
    );
    assert_eq!(
        window(DECEMBER, &offsets(90, 30)),
        Co2Window {
            opens_at_min: 7 * 60 + 35 - 90,
            closes_at_min: 16 * 60 - 30,
        }
    );
}

#[test]
fn zero_offsets_follow_the_light_schedule_exactly() {
    for month in 1..=12 {
        let (sunrise, sunset) = LightingSchedule::solar_bounds(month);

        assert_eq!(
            window(month, &offsets(0, 0)),
            Co2Window {
                opens_at_min: sunrise,
                closes_at_min: sunset,
            },
            "month {month}"
        );
    }
}

#[test]
fn an_offset_longer_than_the_night_saturates_at_midnight() {
    let shifted = window(JUNE, &offsets(600, 1440));

    assert_eq!(shifted.opens_at_min, 0);
    assert_eq!(shifted.closes_at_min, 0);
}

#[test]
fn a_month_outside_the_calendar_uses_the_fallback_bounds() {
    assert_eq!(
        window(13, &offsets(0, 0)),
        Co2Window {
            opens_at_min: 7 * 60,
            closes_at_min: 19 * 60,
        }
    );
}

#[test]
fn the_window_opens_at_its_first_minute() {
    let open = window(JUNE, &Co2Settings::DEFAULT);

    assert!(!open.contains(open.opens_at_min - 1));
    assert!(open.contains(open.opens_at_min));
}

#[test]
fn the_window_closes_at_its_last_minute() {
    let open = window(JUNE, &Co2Settings::DEFAULT);

    assert!(open.contains(open.closes_at_min - 1));
    assert!(!open.contains(open.closes_at_min));
}

#[test]
fn a_window_from_midnight_contains_minute_zero() {
    let from_midnight = Co2Window {
        opens_at_min: 0,
        closes_at_min: 60,
    };

    assert!(from_midnight.contains(0));
    assert!(!from_midnight.contains(60));
}

#[test]
fn an_empty_window_contains_nothing() {
    let empty = Co2Window {
        opens_at_min: 600,
        closes_at_min: 600,
    };

    assert!(!empty.contains(599));
    assert!(!empty.contains(600));
}

#[test]
fn validation_agrees_with_the_window_for_the_widest_offsets() {
    let widest = offsets(0, MAX_OFFSET_MIN);

    for month in 1..=12 {
        let open = window(month, &widest);
        assert!(open.opens_at_min < open.closes_at_min, "month {month}");
    }
    assert_eq!(widest.validate(), Ok(()));
}

#[test]
fn windows_serialize_with_minute_fields() {
    let json = serde_json::to_value(Co2Window {
        opens_at_min: 330,
        closes_at_min: 915,
    })
    .expect("serializes");

    assert_eq!(
        json,
        serde_json::json!({ "opens_at_min": 330, "closes_at_min": 915 })
    );
}
