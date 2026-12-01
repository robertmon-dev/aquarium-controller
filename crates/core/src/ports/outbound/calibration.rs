use crate::domain::calibration::ActiveCalibration;
use crate::ports::outbound::RecordError;

pub trait CalibrationSource {
    fn calibration(&self) -> ActiveCalibration;
}

pub trait CalibrationPersistence {
    fn load(&self) -> Result<Option<ActiveCalibration>, RecordError>;
    fn store(&self, value: &ActiveCalibration) -> Result<(), &'static str>;
}
