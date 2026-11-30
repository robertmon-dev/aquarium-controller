use crate::domain::calibration::Calibration;
use crate::ports::outbound::RecordError;

pub trait CalibrationSource {
    fn calibration(&self) -> Calibration;
}

pub trait CalibrationPersistence {
    fn load(&self) -> Result<Option<Calibration>, RecordError>;
    fn store(&self, value: &Calibration) -> Result<(), &'static str>;
}
