use std::collections::HashMap;

use super::*;
use crate::domain::calibration::{Calibration, PhCalibration};
use crate::domain::heater::{HeaterSettings, ZoneSettings};

fn heater() -> HeaterSettings {
    HeaterSettings {
        tank: ZoneSettings {
            target_celsius: 27.0,
            hysteresis_celsius: 0.3,
        },
        sump: ZoneSettings {
            target_celsius: 26.5,
            hysteresis_celsius: 0.5,
        },
        cutoff_celsius: 30.0,
    }
}

fn calibration() -> Calibration {
    Calibration {
        ph: PhCalibration {
            neutral_volts: 1.52,
            acid_volts: 2.03,
            calibrated_at_celsius: 25.0,
        },
        makeup_tank_celsius: 21.5,
        tds_factor: 0.5,
    }
}

fn legacy_heater_keys(settings: &HeaterSettings) -> HashMap<&'static str, u32> {
    HashMap::from([
        (
            legacy::HEATER_TANK_TARGET,
            settings.tank.target_celsius.to_bits(),
        ),
        (
            legacy::HEATER_TANK_HYSTERESIS,
            settings.tank.hysteresis_celsius.to_bits(),
        ),
        (
            legacy::HEATER_SUMP_TARGET,
            settings.sump.target_celsius.to_bits(),
        ),
        (
            legacy::HEATER_SUMP_HYSTERESIS,
            settings.sump.hysteresis_celsius.to_bits(),
        ),
        (legacy::HEATER_CUTOFF, settings.cutoff_celsius.to_bits()),
    ])
}

fn legacy_calibration_keys(value: &Calibration) -> HashMap<&'static str, u32> {
    HashMap::from([
        (legacy::PH_NEUTRAL, value.ph.neutral_volts.to_bits()),
        (legacy::PH_ACID, value.ph.acid_volts.to_bits()),
        (legacy::PH_CELSIUS, value.ph.calibrated_at_celsius.to_bits()),
        (legacy::MAKEUP_CELSIUS, value.makeup_tank_celsius.to_bits()),
        (legacy::TDS_FACTOR, value.tds_factor.to_bits()),
    ])
}

#[test]
fn heater_settings_round_trip_through_one_record() {
    let bytes = encode_heater(&heater()).expect("encodes");

    assert_eq!(decode_heater(&bytes), Some(heater()));
}

#[test]
fn calibration_round_trips_through_one_record() {
    let active = ActiveCalibration {
        ph_trusted: false,
        ..ActiveCalibration::trusted(calibration())
    };
    let bytes = encode_calibration(&active).expect("encodes");

    assert_eq!(decode_calibration(&bytes), Some(active));
}

#[test]
fn existing_calibration_records_are_trusted_without_the_new_fields() {
    let value = calibration();
    let bytes = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "ph_neutral": value.ph.neutral_volts.to_bits(),
        "ph_acid": value.ph.acid_volts.to_bits(),
        "ph_celsius": value.ph.calibrated_at_celsius.to_bits(),
        "makeup_celsius": value.makeup_tank_celsius.to_bits(),
        "tds_factor": value.tds_factor.to_bits(),
    }))
    .unwrap();

    assert_eq!(
        decode_calibration(&bytes),
        Some(ActiveCalibration::trusted(value))
    );
}

#[test]
fn values_without_a_short_decimal_form_survive_bit_for_bit() {
    let mut settings = heater();
    settings.tank.hysteresis_celsius = 0.1 + 0.2;
    let bytes = encode_heater(&settings).expect("encodes");

    let restored = decode_heater(&bytes).expect("decodes");

    assert_eq!(
        restored.tank.hysteresis_celsius.to_bits(),
        settings.tank.hysteresis_celsius.to_bits()
    );
}

#[test]
fn the_record_names_its_version() {
    let bytes = encode_heater(&heater()).expect("encodes");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");

    assert_eq!(value["version"], 1);
}

#[test]
fn a_record_from_another_version_is_ignored() {
    let bytes = encode_heater(&heater()).expect("encodes");
    let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    value["version"] = serde_json::json!(2);

    assert_eq!(decode_heater(&serde_json::to_vec(&value).unwrap()), None);
}

#[test]
fn a_record_that_fails_validation_is_ignored() {
    let mut settings = heater();
    settings.cutoff_celsius = 20.0;
    let bytes = encode_heater(&settings).expect("encodes");

    assert_eq!(decode_heater(&bytes), None);
}

#[test]
fn a_truncated_record_is_ignored() {
    let bytes = encode_calibration(&ActiveCalibration::trusted(calibration())).expect("encodes");

    assert_eq!(decode_calibration(&bytes[..bytes.len() / 2]), None);
}

#[test]
fn the_legacy_heater_layout_is_read_when_complete() {
    let keys = legacy_heater_keys(&heater());

    let restored = legacy_heater(Some(1), |key| keys.get(key).copied());

    assert_eq!(restored, Some(heater()));
}

#[test]
fn the_legacy_heater_layout_needs_its_version_and_every_key() {
    let mut keys = legacy_heater_keys(&heater());

    assert_eq!(legacy_heater(None, |key| keys.get(key).copied()), None);
    assert_eq!(legacy_heater(Some(2), |key| keys.get(key).copied()), None);

    keys.remove(legacy::HEATER_CUTOFF);
    assert_eq!(legacy_heater(Some(1), |key| keys.get(key).copied()), None);
}

#[test]
fn the_legacy_calibration_layout_is_read_and_validated() {
    let keys = legacy_calibration_keys(&calibration());
    assert_eq!(
        legacy_calibration(Some(1), |key| Ok(keys.get(key).copied())),
        Ok(Some(ActiveCalibration::trusted(calibration())))
    );

    let mut broken = calibration();
    broken.tds_factor = -1.0;
    let keys = legacy_calibration_keys(&broken);
    assert!(matches!(
        legacy_calibration(Some(1), |key| Ok(keys.get(key).copied())),
        Err(RecordError::Damaged(_))
    ));
}

#[test]
fn unreadable_legacy_calibration_is_distinct_from_an_absent_or_incomplete_layout() {
    assert_eq!(legacy_calibration(None, |_| unreachable!()), Ok(None));
    assert!(matches!(
        legacy_calibration(Some(1), |_| Ok(None)),
        Err(RecordError::Damaged(_))
    ));
    let fault = RecordError::Unreadable("flash read failed");
    assert_eq!(legacy_calibration(Some(1), |_| Err(fault)), Err(fault));
}

#[test]
fn a_present_record_wins_and_the_legacy_layout_is_not_consulted() {
    let bytes = encode_heater(&heater()).expect("encodes");

    let restored = restore(Some(&bytes), decode_heater, || -> Option<HeaterSettings> {
        panic!("the legacy layout must not be read once a record exists")
    });

    assert_eq!(restored, Restored::Current(heater()));
}

#[test]
fn without_a_record_the_legacy_layout_is_migrated() {
    let restored = restore(None, decode_heater, || Some(heater()));

    assert_eq!(restored, Restored::Migrated(heater()));
}

#[test]
fn without_either_layout_nothing_is_restored() {
    let restored = restore(None, decode_heater, || None);

    assert_eq!(restored, Restored::Missing);
}

#[test]
fn a_damaged_record_does_not_fall_back_to_older_values() {
    let restored = restore(Some(b"{\"version\":1"), decode_heater, || Some(heater()));

    assert_eq!(restored, Restored::Damaged);
}

mod lighting {
    use super::super::{decode_lighting, encode_lighting};
    use crate::domain::lighting::{ChannelLevels, LightingPalette};

    #[test]
    fn a_palette_round_trips() {
        let palette = LightingPalette {
            moonlight: ChannelLevels::new(1, 2, 3, 4),
            ..LightingPalette::DEFAULT
        };
        let bytes = encode_lighting(&palette).expect("encodes");
        assert_eq!(decode_lighting(&bytes), Some(palette));
    }

    #[test]
    fn an_out_of_range_palette_is_not_restored() {
        let mut palette = LightingPalette::DEFAULT;
        palette.daylight.white_pct = 120;
        let bytes = encode_lighting(&palette).expect("encodes");
        assert_eq!(decode_lighting(&bytes), None);
    }

    #[test]
    fn garbage_is_not_restored() {
        assert_eq!(decode_lighting(b"not json"), None);
    }

    #[test]
    fn a_record_from_another_version_is_not_restored() {
        let bytes = br#"{"version":99,"palette":{"sunrise":{"red_pct":0,"green_pct":0,"blue_pct":0,"white_pct":0},"daylight":{"red_pct":0,"green_pct":0,"blue_pct":0,"white_pct":0},"sunset":{"red_pct":0,"green_pct":0,"blue_pct":0,"white_pct":0},"moonlight":{"red_pct":0,"green_pct":0,"blue_pct":0,"white_pct":0}}}"#;
        assert_eq!(decode_lighting(bytes), None);
    }
}

mod co2 {
    use super::super::{
        decode_co2_lockout, decode_co2_settings, encode_co2_lockout, encode_co2_settings,
        CO2_LOCKOUT_RECORD_KEY, CO2_SETTINGS_RECORD_KEY,
    };
    use crate::domain::co2::{Co2Lockout, Co2Settings, PhLatch};

    const NVS_KEY_MAX_LEN: usize = 15;

    fn settings() -> Co2Settings {
        Co2Settings {
            open_before_sunrise_min: 90,
            close_before_sunset_min: 45,
            ph_floor: 6.35,
            ph_trip_s: 120,
        }
    }

    #[test]
    fn the_record_keys_fit_an_nvs_key() {
        assert!(CO2_SETTINGS_RECORD_KEY.len() <= NVS_KEY_MAX_LEN);
        assert!(CO2_LOCKOUT_RECORD_KEY.len() <= NVS_KEY_MAX_LEN);
        assert_ne!(CO2_SETTINGS_RECORD_KEY, CO2_LOCKOUT_RECORD_KEY);
    }

    #[test]
    fn settings_round_trip_bit_for_bit() {
        let bytes = encode_co2_settings(&settings()).expect("encodes");

        let restored = decode_co2_settings(&bytes).expect("decodes");

        assert_eq!(restored, settings());
        assert_eq!(restored.ph_floor.to_bits(), settings().ph_floor.to_bits());
    }

    #[test]
    fn the_settings_record_layout_is_stable() {
        let bytes = br#"{"version":1,"open_before_sunrise_min":60,"close_before_sunset_min":60,"ph_floor":1087163597,"ph_trip_s":60}"#;

        assert_eq!(decode_co2_settings(bytes), Some(Co2Settings::DEFAULT));
    }

    #[test]
    fn settings_outside_their_limits_are_not_restored() {
        let mut broken = settings();
        broken.ph_floor = 9.0;
        let bytes = encode_co2_settings(&broken).expect("encodes");

        assert_eq!(decode_co2_settings(&bytes), None);
    }

    #[test]
    fn settings_with_a_floor_that_is_not_a_finite_number_are_not_restored() {
        for ph_floor in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let broken = Co2Settings {
                ph_floor,
                ..settings()
            };
            let bytes = encode_co2_settings(&broken).expect("encodes");

            assert_eq!(decode_co2_settings(&bytes), None, "{ph_floor}");
        }
    }

    #[test]
    fn a_truncated_settings_record_is_not_restored() {
        let bytes = encode_co2_settings(&settings()).expect("encodes");

        for length in [0, 1, bytes.len() / 2, bytes.len() - 1] {
            assert_eq!(decode_co2_settings(&bytes[..length]), None, "{length}");
        }
    }

    #[test]
    fn a_settings_record_from_another_version_is_not_restored() {
        let bytes = br#"{"version":2,"open_before_sunrise_min":60,"close_before_sunset_min":60,"ph_floor":1087163597,"ph_trip_s":60}"#;

        assert_eq!(decode_co2_settings(bytes), None);
    }

    #[test]
    fn a_lockout_round_trips_with_and_without_a_latch() {
        for lockout in [
            Co2Lockout::default(),
            Co2Lockout::SAFE,
            Co2Lockout {
                manual_lock: false,
                ph_latch: Some(PhLatch {
                    tripped_at_epoch_s: Some(1_796_380_000),
                    ph: 6.31,
                }),
            },
            Co2Lockout {
                manual_lock: true,
                ph_latch: Some(PhLatch {
                    tripped_at_epoch_s: None,
                    ph: 6.31,
                }),
            },
        ] {
            let bytes = encode_co2_lockout(&lockout).expect("encodes");

            assert_eq!(decode_co2_lockout(&bytes), Some(lockout));
        }
    }

    #[test]
    fn the_lockout_record_layout_is_stable() {
        let bytes = br#"{"version":1,"manual_lock":false,"ph_latch":{"tripped_at_epoch_s":null,"ph":1086953882}}"#;

        assert_eq!(
            decode_co2_lockout(bytes),
            Some(Co2Lockout {
                manual_lock: false,
                ph_latch: Some(PhLatch {
                    tripped_at_epoch_s: None,
                    ph: 6.3,
                }),
            })
        );
    }

    #[test]
    fn a_lockout_without_a_latch_is_written_as_an_explicit_null() {
        let bytes = encode_co2_lockout(&Co2Lockout::SAFE).expect("encodes");

        assert_eq!(
            bytes,
            br#"{"version":1,"manual_lock":true,"ph_latch":null}"#
        );
        assert_eq!(decode_co2_lockout(&bytes), Some(Co2Lockout::SAFE));
    }

    #[test]
    fn a_lockout_record_without_the_latch_field_is_not_restored() {
        for bytes in [
            br#"{"version":1,"manual_lock":false}"#.as_slice(),
            br#"{"version":1,"manual_lock":true}"#.as_slice(),
        ] {
            assert_eq!(decode_co2_lockout(bytes), None);
        }
    }

    #[test]
    fn a_lockout_with_an_implausible_latch_ph_is_not_restored() {
        for ph in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -0.1,
            14.1,
            1.0e9,
        ] {
            for manual_lock in [false, true] {
                let lockout = Co2Lockout {
                    manual_lock,
                    ph_latch: Some(PhLatch {
                        tripped_at_epoch_s: Some(1_796_380_000),
                        ph,
                    }),
                };
                let bytes = encode_co2_lockout(&lockout).expect("encodes");

                assert_eq!(decode_co2_lockout(&bytes), None, "{ph}");
            }
        }
    }

    #[test]
    fn a_lockout_keeps_a_latch_ph_at_either_end_of_the_scale() {
        for ph in [0.0, 14.0] {
            let lockout = Co2Lockout {
                manual_lock: false,
                ph_latch: Some(PhLatch {
                    tripped_at_epoch_s: None,
                    ph,
                }),
            };
            let bytes = encode_co2_lockout(&lockout).expect("encodes");

            assert_eq!(decode_co2_lockout(&bytes), Some(lockout));
        }
    }

    #[test]
    fn a_truncated_lockout_record_is_not_restored() {
        let lockout = Co2Lockout {
            manual_lock: true,
            ph_latch: Some(PhLatch {
                tripped_at_epoch_s: Some(1_796_380_000),
                ph: 6.31,
            }),
        };
        let bytes = encode_co2_lockout(&lockout).expect("encodes");

        for length in [0, 1, bytes.len() / 2, bytes.len() - 1] {
            assert_eq!(decode_co2_lockout(&bytes[..length]), None, "{length}");
        }
    }

    #[test]
    fn a_damaged_or_foreign_lockout_record_is_not_restored() {
        assert_eq!(decode_co2_lockout(b"{\"version\":1,\"manual_lock\""), None);
        assert_eq!(
            decode_co2_lockout(br#"{"version":2,"manual_lock":false,"ph_latch":null}"#),
            None
        );
        assert_eq!(decode_co2_lockout(b"not json"), None);
    }
}
