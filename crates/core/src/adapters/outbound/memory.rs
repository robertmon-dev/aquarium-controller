mod co2;

pub use co2::VolatileCo2Store;

use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::watch;
use tokio::time::Instant;

use crate::domain::calibration::Calibration;
use crate::domain::heater::HeaterSettings;
use crate::domain::lighting::LightingPalette;
use crate::domain::metrics::{ProbeVoltagesDto, TankTelemetryDto};
use crate::domain::reservoir::ReservoirTelemetry;
use crate::domain::water::{ExpanderStatus, WaterLevelSnapshot};
use crate::ports::inbound::{ProbeVoltageQuery, TelemetryQuery};
use crate::ports::outbound::{
    CalibrationPersistence, HeaterPersistence, LeakSource, LevelSample, LightingPersistence,
    PhSample, PhSampleSink, ProbeVoltageSink, PumpRecord, PumpStore, RecordError, ReservoirRecord,
    ReservoirStatusSource, ReservoirStore, TdsSample, TdsSampleSink, TelemetrySink,
    TemperatureSample, TemperatureSampleSink, WaterLevelSink, WaterLevelSource,
};

pub struct InMemoryTelemetryStore {
    tx: watch::Sender<TankTelemetryDto>,
    temperature: watch::Sender<Option<TemperatureSample>>,
    tds: watch::Sender<Option<TdsSample>>,
    ph: watch::Sender<Option<PhSample>>,
    probes: Mutex<ProbeVoltagesDto>,
}

impl InMemoryTelemetryStore {
    pub fn new() -> Self {
        Self {
            tx: watch::channel(TankTelemetryDto::empty()).0,
            temperature: watch::channel(None).0,
            tds: watch::channel(None).0,
            ph: watch::channel(None).0,
            probes: Mutex::new(ProbeVoltagesDto::NEVER_SAMPLED),
        }
    }

    pub fn subscribe_temperature(&self) -> watch::Receiver<Option<TemperatureSample>> {
        self.temperature.subscribe()
    }

    pub fn subscribe_tds(&self) -> watch::Receiver<Option<TdsSample>> {
        self.tds.subscribe()
    }

    pub fn subscribe_ph(&self) -> watch::Receiver<Option<PhSample>> {
        self.ph.subscribe()
    }
}

impl Default for InMemoryTelemetryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetrySink for InMemoryTelemetryStore {
    fn publish(&self, snapshot: TankTelemetryDto) {
        self.tx.send_replace(snapshot);
    }
}

impl TelemetryQuery for InMemoryTelemetryStore {
    fn snapshot(&self) -> TankTelemetryDto {
        self.tx.borrow().clone()
    }

    fn subscribe(&self) -> watch::Receiver<TankTelemetryDto> {
        self.tx.subscribe()
    }
}

impl TelemetrySink for Arc<InMemoryTelemetryStore> {
    fn publish(&self, snapshot: TankTelemetryDto) {
        self.as_ref().publish(snapshot);
    }
}

impl TemperatureSampleSink for InMemoryTelemetryStore {
    fn publish_temperature(&self, sample: TemperatureSample) {
        self.temperature.send_replace(Some(sample));
    }
}

impl TemperatureSampleSink for Arc<InMemoryTelemetryStore> {
    fn publish_temperature(&self, sample: TemperatureSample) {
        self.as_ref().publish_temperature(sample);
    }
}

impl TdsSampleSink for InMemoryTelemetryStore {
    fn publish_tds(&self, sample: TdsSample) {
        self.tds.send_replace(Some(sample));
    }
}

impl TdsSampleSink for Arc<InMemoryTelemetryStore> {
    fn publish_tds(&self, sample: TdsSample) {
        self.as_ref().publish_tds(sample);
    }
}

impl PhSampleSink for InMemoryTelemetryStore {
    fn publish_ph(&self, sample: PhSample) {
        self.ph.send_replace(Some(sample));
    }
}

impl PhSampleSink for Arc<InMemoryTelemetryStore> {
    fn publish_ph(&self, sample: PhSample) {
        self.as_ref().publish_ph(sample);
    }
}

impl ProbeVoltageSink for InMemoryTelemetryStore {
    fn publish_volts(&self, ph: Option<f32>, tds: Option<f32>, sampled_at_epoch_s: u64) {
        *self.probes.lock().expect("probe voltage mutex poisoned") = ProbeVoltagesDto {
            ph,
            tds,
            sampled_at_epoch_s,
        };
    }
}

impl ProbeVoltageSink for Arc<InMemoryTelemetryStore> {
    fn publish_volts(&self, ph: Option<f32>, tds: Option<f32>, sampled_at_epoch_s: u64) {
        self.as_ref().publish_volts(ph, tds, sampled_at_epoch_s);
    }
}

impl ProbeVoltageQuery for InMemoryTelemetryStore {
    fn probe_voltages(&self) -> ProbeVoltagesDto {
        *self.probes.lock().expect("probe voltage mutex poisoned")
    }
}

pub struct InMemoryWaterLevelStore {
    tx: watch::Sender<Option<LevelSample>>,
    expander: Mutex<Option<ExpanderStatus>>,
}

impl InMemoryWaterLevelStore {
    pub fn new() -> Self {
        Self {
            tx: watch::channel(None).0,
            expander: Mutex::new(None),
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<LevelSample>> {
        self.tx.subscribe()
    }
}

impl Default for InMemoryWaterLevelStore {
    fn default() -> Self {
        Self::new()
    }
}

impl WaterLevelSink for InMemoryWaterLevelStore {
    fn publish(&self, snapshot: WaterLevelSnapshot) {
        self.tx.send_replace(Some(LevelSample {
            levels: snapshot,
            measured_at: Instant::now(),
        }));
    }

    fn report_expander(&self, status: ExpanderStatus) {
        *self.expander.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
    }
}

impl WaterLevelSource for InMemoryWaterLevelStore {
    fn levels(&self) -> Option<LevelSample> {
        self.tx.borrow().clone()
    }

    fn expander(&self) -> Option<ExpanderStatus> {
        *self.expander.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl WaterLevelSink for Arc<InMemoryWaterLevelStore> {
    fn publish(&self, snapshot: WaterLevelSnapshot) {
        self.as_ref().publish(snapshot);
    }

    fn report_expander(&self, status: ExpanderStatus) {
        self.as_ref().report_expander(status);
    }
}

impl WaterLevelSource for Arc<InMemoryWaterLevelStore> {
    fn levels(&self) -> Option<LevelSample> {
        self.as_ref().levels()
    }

    fn expander(&self) -> Option<ExpanderStatus> {
        self.as_ref().expander()
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct ReadFault {
    failing: bool,
    damaged: bool,
}

impl ReadFault {
    fn check(self, reason: &'static str) -> Result<(), RecordError> {
        if self.failing {
            return Err(RecordError::Unreadable(reason));
        }

        if self.damaged {
            return Err(RecordError::Damaged(reason));
        }

        Ok(())
    }
}

#[derive(Debug)]
struct Slot<T> {
    value: Option<T>,
    fault: ReadFault,
    failing_writes: bool,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            value: None,
            fault: ReadFault::default(),
            failing_writes: false,
        }
    }
}

impl<T: Copy> Slot<T> {
    fn load(&self, reason: &'static str) -> Result<Option<T>, RecordError> {
        self.fault.check(reason)?;

        Ok(self.value)
    }

    fn store(&mut self, value: &T, reason: &'static str) -> Result<(), &'static str> {
        if self.failing_writes {
            return Err(reason);
        }

        self.value = Some(*value);
        self.fault.damaged = false;

        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct VolatileCalibrationStore {
    slot: Mutex<Slot<Calibration>>,
}

impl VolatileCalibrationStore {
    pub fn stored(&self) -> Option<Calibration> {
        self.slot().value
    }

    pub fn put(&self, value: Calibration) {
        self.slot().value = Some(value);
    }

    pub fn fail_reads(&self, failing: bool) {
        self.slot().fault.failing = failing;
    }

    pub fn damage(&self, damaged: bool) {
        self.slot().fault.damaged = damaged;
    }

    pub fn fail_writes(&self, failing: bool) {
        self.slot().failing_writes = failing;
    }

    fn slot(&self) -> MutexGuard<'_, Slot<Calibration>> {
        self.slot.lock().expect("calibration store mutex poisoned")
    }
}

impl CalibrationPersistence for VolatileCalibrationStore {
    fn load(&self) -> Result<Option<Calibration>, RecordError> {
        self.slot().load("volatile calibration store: read failed")
    }

    fn store(&self, value: &Calibration) -> Result<(), &'static str> {
        self.slot()
            .store(value, "volatile calibration store: write failed")
    }
}

impl<T: CalibrationPersistence + ?Sized> CalibrationPersistence for Arc<T> {
    fn load(&self) -> Result<Option<Calibration>, RecordError> {
        self.as_ref().load()
    }

    fn store(&self, value: &Calibration) -> Result<(), &'static str> {
        self.as_ref().store(value)
    }
}

#[derive(Debug, Default)]
pub struct VolatileHeaterStore {
    slot: Mutex<Slot<HeaterSettings>>,
}

impl VolatileHeaterStore {
    pub fn stored(&self) -> Option<HeaterSettings> {
        self.slot().value
    }

    pub fn put(&self, value: HeaterSettings) {
        self.slot().value = Some(value);
    }

    pub fn fail_reads(&self, failing: bool) {
        self.slot().fault.failing = failing;
    }

    pub fn damage(&self, damaged: bool) {
        self.slot().fault.damaged = damaged;
    }

    pub fn fail_writes(&self, failing: bool) {
        self.slot().failing_writes = failing;
    }

    fn slot(&self) -> MutexGuard<'_, Slot<HeaterSettings>> {
        self.slot.lock().expect("heater store mutex poisoned")
    }
}

impl HeaterPersistence for VolatileHeaterStore {
    fn load(&self) -> Result<Option<HeaterSettings>, RecordError> {
        self.slot().load("volatile heater store: read failed")
    }

    fn store(&self, value: &HeaterSettings) -> Result<(), &'static str> {
        self.slot()
            .store(value, "volatile heater store: write failed")
    }
}

impl<T: HeaterPersistence + ?Sized> HeaterPersistence for Arc<T> {
    fn load(&self) -> Result<Option<HeaterSettings>, RecordError> {
        self.as_ref().load()
    }

    fn store(&self, value: &HeaterSettings) -> Result<(), &'static str> {
        self.as_ref().store(value)
    }
}

#[derive(Debug, Default)]
pub struct VolatileLightingStore {
    slot: Mutex<Slot<LightingPalette>>,
}

impl VolatileLightingStore {
    pub fn stored(&self) -> Option<LightingPalette> {
        self.slot().value
    }

    pub fn put(&self, value: LightingPalette) {
        self.slot().value = Some(value);
    }

    pub fn fail_reads(&self, failing: bool) {
        self.slot().fault.failing = failing;
    }

    pub fn damage(&self, damaged: bool) {
        self.slot().fault.damaged = damaged;
    }

    pub fn fail_writes(&self, failing: bool) {
        self.slot().failing_writes = failing;
    }

    fn slot(&self) -> MutexGuard<'_, Slot<LightingPalette>> {
        self.slot.lock().expect("lighting store mutex poisoned")
    }
}

impl LightingPersistence for VolatileLightingStore {
    fn load(&self) -> Result<Option<LightingPalette>, RecordError> {
        self.slot().load("volatile lighting store: read failed")
    }

    fn store(&self, value: &LightingPalette) -> Result<(), &'static str> {
        self.slot()
            .store(value, "volatile lighting store: write failed")
    }
}

impl<T: LightingPersistence + ?Sized> LightingPersistence for Arc<T> {
    fn load(&self) -> Result<Option<LightingPalette>, RecordError> {
        self.as_ref().load()
    }

    fn store(&self, value: &LightingPalette) -> Result<(), &'static str> {
        self.as_ref().store(value)
    }
}

#[derive(Default)]
pub struct VolatilePumpStore {
    records: Mutex<[Option<Vec<u8>>; PumpRecord::COUNT]>,
    faults: Mutex<[ReadFault; PumpRecord::COUNT]>,
}

impl VolatilePumpStore {
    pub fn get(&self, record: PumpRecord) -> Option<Vec<u8>> {
        self.records()[record.index()].clone()
    }

    pub fn put(&self, record: PumpRecord, bytes: Vec<u8>) {
        self.records()[record.index()] = Some(bytes);
    }

    pub fn fail_reads(&self, record: PumpRecord, failing: bool) {
        self.faults()[record.index()].failing = failing;
    }

    pub fn damage(&self, record: PumpRecord, damaged: bool) {
        self.faults()[record.index()].damaged = damaged;
    }

    fn records(&self) -> MutexGuard<'_, [Option<Vec<u8>>; PumpRecord::COUNT]> {
        self.records.lock().expect("pump store mutex poisoned")
    }

    fn faults(&self) -> MutexGuard<'_, [ReadFault; PumpRecord::COUNT]> {
        self.faults.lock().expect("pump store mutex poisoned")
    }
}

impl PumpStore for VolatilePumpStore {
    fn load(&self, record: PumpRecord) -> Result<Option<Vec<u8>>, RecordError> {
        self.faults()[record.index()].check("volatile pump store: read failed")?;

        Ok(self.get(record))
    }

    fn store(&self, record: PumpRecord, bytes: &[u8]) -> Result<(), &'static str> {
        self.put(record, bytes.to_vec());
        self.damage(record, false);
        Ok(())
    }

    fn erase(&self, record: PumpRecord) -> Result<(), &'static str> {
        self.records()[record.index()] = None;
        self.damage(record, false);
        Ok(())
    }
}

#[derive(Default)]
pub struct VolatileReservoirStore {
    records: Mutex<[Option<Vec<u8>>; ReservoirRecord::COUNT]>,
    faults: Mutex<[ReadFault; ReservoirRecord::COUNT]>,
}

impl VolatileReservoirStore {
    pub fn get(&self, record: ReservoirRecord) -> Option<Vec<u8>> {
        self.records()[record.index()].clone()
    }

    pub fn put(&self, record: ReservoirRecord, bytes: Vec<u8>) {
        self.records()[record.index()] = Some(bytes);
    }

    pub fn fail_reads(&self, record: ReservoirRecord, failing: bool) {
        self.faults()[record.index()].failing = failing;
    }

    pub fn damage(&self, record: ReservoirRecord, damaged: bool) {
        self.faults()[record.index()].damaged = damaged;
    }

    fn records(&self) -> MutexGuard<'_, [Option<Vec<u8>>; ReservoirRecord::COUNT]> {
        self.records.lock().expect("barrel store mutex poisoned")
    }

    fn faults(&self) -> MutexGuard<'_, [ReadFault; ReservoirRecord::COUNT]> {
        self.faults.lock().expect("barrel store mutex poisoned")
    }
}

impl ReservoirStore for VolatileReservoirStore {
    fn load(&self, record: ReservoirRecord) -> Result<Option<Vec<u8>>, RecordError> {
        self.faults()[record.index()].check("volatile barrel store: read failed")?;

        Ok(self.get(record))
    }

    fn store(&self, record: ReservoirRecord, bytes: &[u8]) -> Result<(), &'static str> {
        self.put(record, bytes.to_vec());
        self.damage(record, false);
        Ok(())
    }

    fn erase(&self, record: ReservoirRecord) -> Result<(), &'static str> {
        self.records()[record.index()] = None;
        self.damage(record, false);
        Ok(())
    }
}

pub struct NoLeakSensor;

impl LeakSource for NoLeakSensor {
    fn leak(&self) -> Option<bool> {
        None
    }
}

pub struct NoReservoir;

impl ReservoirStatusSource for NoReservoir {
    fn reservoir_telemetry(&self) -> ReservoirTelemetry {
        ReservoirTelemetry::UNAVAILABLE
    }
}

#[cfg(test)]
mod tests;
