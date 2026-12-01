use crate::domain::metrics::ProbeVoltagesDto;

pub trait ProbeVoltageSink {
    fn publish_volts(&self, sample: ProbeVoltagesDto);
}
