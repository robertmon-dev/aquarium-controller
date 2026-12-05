use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::application::debug::DebugPorts;
use crate::domain::debug::DebugOutput;
use crate::domain::heater::HeaterId;
use crate::domain::lighting::{ChannelLevels, RgbwChannel};
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;
use crate::ports::outbound::{
    Co2Valve, DebugHardware, HeaterOutputs, LightingOutputs, PumpOutputs, ReservoirOutputs,
    SumpLightOutputs,
};

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn push(&self, entry: String) {
        self.0.lock().unwrap().push(entry);
    }

    fn entries(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

struct Pumps(Log);
struct Barrel(Log);
struct Heaters(Log);
struct Rgbw(Log, Arc<AtomicBool>);
struct Sump(Log);
struct Valve(Log);

impl PumpOutputs for Pumps {
    fn set(&mut self, id: PumpId, on: bool) -> Result<(), &'static str> {
        self.0.push(format!("pump {} {on}", id.name()));
        Ok(())
    }
}

impl ReservoirOutputs for Barrel {
    fn set(&mut self, channel: ReservoirChannel, on: bool) -> Result<(), &'static str> {
        self.0.push(format!("barrel {} {on}", channel.name()));
        Ok(())
    }
}

impl HeaterOutputs for Heaters {
    fn set(&mut self, id: HeaterId, on: bool) -> Result<(), &'static str> {
        self.0.push(format!("heater {} {on}", id.name()));
        Ok(())
    }
}

impl LightingOutputs for Rgbw {
    fn set_levels(&mut self, levels: ChannelLevels) -> Result<(), &'static str> {
        if self.1.swap(false, Ordering::SeqCst) {
            return Err("ledc refused");
        }
        self.0.push(format!(
            "rgbw {} {} {} {}",
            levels.red_pct, levels.green_pct, levels.blue_pct, levels.white_pct
        ));
        Ok(())
    }
}

impl SumpLightOutputs for Sump {
    fn set(&mut self, on: bool) -> Result<(), &'static str> {
        self.0.push(format!("sump {on}"));
        Ok(())
    }
}

impl Co2Valve for Valve {
    fn set(&mut self, open: bool) -> Result<(), &'static str> {
        self.0.push(format!("co2 {open}"));
        Ok(())
    }
}

fn no_failure() -> Arc<AtomicBool> {
    Arc::default()
}

fn ports(
    log: &Log,
    rgbw_fails_next: &Arc<AtomicBool>,
) -> DebugPorts<Pumps, Barrel, Heaters, Rgbw, Sump, Valve> {
    DebugPorts::new(
        Pumps(log.clone()),
        Barrel(log.clone()),
        Heaters(log.clone()),
        Rgbw(log.clone(), rgbw_fails_next.clone()),
        Sump(log.clone()),
        Valve(log.clone()),
    )
}

#[test]
fn routes_each_output_to_its_port() {
    let log = Log::default();
    let mut hardware = ports(&log, &no_failure());

    hardware
        .apply(DebugOutput::Pump(PumpId::Makeup), 100)
        .unwrap();
    hardware
        .apply(DebugOutput::Reservoir(ReservoirChannel::Mixer), 0)
        .unwrap();
    hardware
        .apply(DebugOutput::Heater(HeaterId::Sump), 100)
        .unwrap();
    hardware.apply(DebugOutput::SumpLight, 100).unwrap();
    hardware.apply(DebugOutput::Co2, 100).unwrap();
    hardware.apply(DebugOutput::Co2, 0).unwrap();

    assert_eq!(
        log.entries(),
        [
            "pump makeup true",
            "barrel mixer false",
            "heater sump true",
            "sump true",
            "co2 true",
            "co2 false",
        ]
    );
}

#[test]
fn rgbw_keeps_the_other_channels_when_one_changes() {
    let log = Log::default();
    let mut hardware = ports(&log, &no_failure());

    hardware
        .apply(DebugOutput::Rgbw(RgbwChannel::Red), 40)
        .unwrap();
    hardware
        .apply(DebugOutput::Rgbw(RgbwChannel::White), 70)
        .unwrap();

    assert_eq!(log.entries(), ["rgbw 40 0 0 0", "rgbw 40 0 0 70"]);
}

#[test]
fn a_failed_rgbw_write_keeps_the_previous_levels() {
    let log = Log::default();
    let fail_next = no_failure();
    let mut hardware = ports(&log, &fail_next);
    hardware
        .apply(DebugOutput::Rgbw(RgbwChannel::Red), 40)
        .unwrap();

    fail_next.store(true, Ordering::SeqCst);
    assert_eq!(
        hardware.apply(DebugOutput::Rgbw(RgbwChannel::Green), 50),
        Err("ledc refused")
    );
    hardware
        .apply(DebugOutput::Rgbw(RgbwChannel::Blue), 20)
        .unwrap();

    assert_eq!(log.entries(), ["rgbw 40 0 0 0", "rgbw 40 0 20 0"]);
}

#[test]
fn switching_off_reaches_every_group() {
    let log = Log::default();
    let mut hardware = ports(&log, &no_failure());

    hardware
        .apply(DebugOutput::Pump(PumpId::Return), 0)
        .unwrap();
    hardware
        .apply(DebugOutput::Heater(HeaterId::Tank), 0)
        .unwrap();
    hardware.apply(DebugOutput::SumpLight, 0).unwrap();

    assert_eq!(
        log.entries(),
        ["pump return false", "heater tank false", "sump false"]
    );
}

#[test]
fn an_rgbw_channel_set_to_zero_keeps_the_other_channels() {
    let log = Log::default();
    let mut hardware = ports(&log, &no_failure());

    hardware
        .apply(DebugOutput::Rgbw(RgbwChannel::Red), 40)
        .unwrap();
    hardware
        .apply(DebugOutput::Rgbw(RgbwChannel::White), 70)
        .unwrap();
    hardware
        .apply(DebugOutput::Rgbw(RgbwChannel::Red), 0)
        .unwrap();

    assert_eq!(
        log.entries(),
        ["rgbw 40 0 0 0", "rgbw 40 0 0 70", "rgbw 0 0 0 70"]
    );
}
