use crate::application::debug::stored_ph_floor;
use crate::domain::co2::{Co2Lockout, Co2Settings};
use crate::ports::outbound::{Co2Persistence, RecordError};

struct Stored(Result<Option<Co2Settings>, RecordError>);

impl Co2Persistence for Stored {
    fn load_settings(&self) -> Result<Option<Co2Settings>, RecordError> {
        self.0
    }

    fn store_settings(&self, _value: &Co2Settings) -> Result<(), &'static str> {
        unreachable!("debug never writes the CO2 settings")
    }

    fn load_lockout(&self) -> Result<Option<Co2Lockout>, RecordError> {
        unreachable!("debug never reads the CO2 lockout")
    }

    fn store_lockout(&self, _value: &Co2Lockout) -> Result<(), &'static str> {
        unreachable!("debug never writes the CO2 lockout")
    }
}

#[test]
fn uses_the_stored_floor() {
    let stored = Co2Settings {
        ph_floor: 6.8,
        ..Co2Settings::DEFAULT
    };

    assert_eq!(
        stored_ph_floor(&Stored(Ok(Some(stored))), Co2Settings::DEFAULT),
        6.8
    );
}

#[test]
fn a_missing_record_uses_the_default_floor() {
    assert_eq!(
        stored_ph_floor(&Stored(Ok(None)), Co2Settings::DEFAULT),
        Co2Settings::DEFAULT.ph_floor
    );
}

#[test]
fn a_read_error_uses_the_default_floor() {
    assert_eq!(
        stored_ph_floor(
            &Stored(Err(RecordError::Unreadable("nvs unreadable"))),
            Co2Settings::DEFAULT
        ),
        Co2Settings::DEFAULT.ph_floor
    );
}

#[test]
fn a_damaged_record_uses_the_default_floor() {
    assert_eq!(
        stored_ph_floor(
            &Stored(Err(RecordError::Damaged("bad checksum"))),
            Co2Settings::DEFAULT
        ),
        Co2Settings::DEFAULT.ph_floor
    );
}

#[test]
fn invalid_stored_settings_use_the_default_floor() {
    let invalid = Co2Settings {
        ph_floor: 9.0,
        ..Co2Settings::DEFAULT
    };

    assert_eq!(
        stored_ph_floor(&Stored(Ok(Some(invalid))), Co2Settings::DEFAULT),
        Co2Settings::DEFAULT.ph_floor
    );
}
