use crate::domain::debug::DebugOutput;
use crate::domain::lighting::ChannelLevels;
use crate::ports::outbound::{
    Co2Valve, DebugHardware, HeaterOutputs, LightingOutputs, PumpOutputs, ReservoirOutputs,
    SumpLightOutputs,
};

pub struct DebugPorts<P, R, H, L, S, V> {
    pumps: P,
    reservoir: R,
    heaters: H,
    rgbw: L,
    sump_light: S,
    co2: V,
    levels: ChannelLevels,
}

impl<P, R, H, L, S, V> DebugPorts<P, R, H, L, S, V> {
    pub const fn new(pumps: P, reservoir: R, heaters: H, rgbw: L, sump_light: S, co2: V) -> Self {
        Self {
            pumps,
            reservoir,
            heaters,
            rgbw,
            sump_light,
            co2,
            levels: ChannelLevels::OFF,
        }
    }
}

impl<P, R, H, L, S, V> DebugHardware for DebugPorts<P, R, H, L, S, V>
where
    P: PumpOutputs,
    R: ReservoirOutputs,
    H: HeaterOutputs,
    L: LightingOutputs,
    S: SumpLightOutputs,
    V: Co2Valve,
{
    fn apply(&mut self, output: DebugOutput, level: u8) -> Result<(), &'static str> {
        let on = level > 0;

        match output {
            DebugOutput::Pump(id) => self.pumps.set(id, on),
            DebugOutput::Reservoir(channel) => self.reservoir.set(channel, on),
            DebugOutput::Heater(id) => self.heaters.set(id, on),
            DebugOutput::Rgbw(channel) => {
                let next = self.levels.with(channel, level);
                self.rgbw.set_levels(next)?;
                self.levels = next;
                Ok(())
            }
            DebugOutput::SumpLight => self.sump_light.set(on),
            DebugOutput::Co2 => self.co2.set(on),
        }
    }
}
