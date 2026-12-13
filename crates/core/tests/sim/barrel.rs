use aquarium_core::domain::reservoir::{ReservoirChannel, ReservoirSettings};
use aquarium_core::ports::outbound::ReservoirOutputs;

use super::{Aquarium, Water};

pub const BARREL_TARGET_PPM: u16 = 150;

#[derive(Debug, Clone, Copy)]
pub struct BarrelRig {
    pub valves: [bool; 4],
    pub probe_ppm: Option<f32>,
    pub capacity_l: f64,
    pub ro_lph: f64,
    pub tap_lph: f64,
    pub poured_l: f64,
}

impl BarrelRig {
    pub const PLUMBED: Self = Self {
        valves: [false; 4],
        probe_ppm: Some(BARREL_TARGET_PPM as f32),
        capacity_l: 120.0,
        ro_lph: 60.0,
        tap_lph: 1200.0,
        poured_l: 0.0,
    };
}

pub fn barrel_settings() -> ReservoirSettings {
    let mut settings = ReservoirSettings::DEFAULT;
    settings.target_tds_ppm = Some(BARREL_TARGET_PPM);
    settings.flow_lph.ro = Some(60);
    settings.flow_lph.tap = Some(1200);
    settings
}

impl Aquarium {
    pub(super) fn pour_into_barrel(&mut self, dt: f64) {
        let Some(mut rig) = self.barrel else {
            return;
        };
        let on = |channel: ReservoirChannel| rig.valves[channel.index()];
        let mut lph = 0.0;
        if on(ReservoirChannel::RoValve) && on(ReservoirChannel::Booster) {
            lph += rig.ro_lph;
        }
        if on(ReservoirChannel::TapValve) {
            lph += rig.tap_lph;
        }
        let poured = (lph * dt / 3600.0).min((rig.capacity_l - self.reservoir_l).max(0.0));
        self.reservoir_l += poured;
        self.supplied_l += poured;
        rig.poured_l += poured;
        self.barrel = Some(rig);
    }

    pub fn inlet_open(&self) -> bool {
        self.barrel.is_some_and(|rig| {
            rig.valves[ReservoirChannel::TapValve.index()]
                || rig.valves[ReservoirChannel::RoValve.index()]
        })
    }
}

pub struct SimValves(pub Water);

impl ReservoirOutputs for SimValves {
    fn set(&mut self, channel: ReservoirChannel, on: bool) -> Result<(), &'static str> {
        if let Some(rig) = &mut self.0.lock().expect("aquarium poisoned").barrel {
            rig.valves[channel.index()] = on;
        }
        Ok(())
    }
}
