use serde::{Deserialize, Serialize};

use super::duty::DutyLimits;
use super::fill::{FillPlan, TDS_WAIT_MS};
use crate::domain::pump::nullable;

pub const MAX_TDS_PPM: u16 = 2000;
pub const MAX_FLOW_LPH: u32 = 10_000;
pub const OVERTIME_PCT: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct InletFlows {
    #[serde(default)]
    pub ro: Option<u32>,

    #[serde(default)]
    pub tap: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct ReservoirSettings {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub auto_fill: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub refill_debounce_s: u32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub empty_fill_s: u32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub target_tds_ppm: Option<u16>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub tolerance_ppm: u16,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub tap_pulse_s: u16,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ro_pulse_s: u16,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub mix_s: u16,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub max_duration_s: u32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub inlet_max_on_s: u32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub inlet_rest_s: u32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub flow_lph: InletFlows,
}

impl Default for ReservoirSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

fn within<T: PartialOrd>(
    value: T,
    low: T,
    high: T,
    reason: &'static str,
) -> Result<(), &'static str> {
    if value < low || value > high {
        Err(reason)
    } else {
        Ok(())
    }
}

impl ReservoirSettings {
    pub const DEFAULT: Self = Self {
        auto_fill: false,
        refill_debounce_s: 600,
        empty_fill_s: 7200,
        target_tds_ppm: None,
        tolerance_ppm: 10,
        tap_pulse_s: 5,
        ro_pulse_s: 120,
        mix_s: 60,
        max_duration_s: 25_200,
        inlet_max_on_s: 5400,
        inlet_rest_s: 900,
        flow_lph: InletFlows {
            ro: None,
            tap: None,
        },
    };

    pub fn validate(&self) -> Result<(), &'static str> {
        within(
            self.refill_debounce_s,
            60,
            7200,
            "refill_debounce_s must be between 60 and 7200",
        )?;
        within(
            self.empty_fill_s,
            600,
            43_200,
            "empty_fill_s must be between 600 and 43200",
        )?;
        if let Some(target) = self.target_tds_ppm {
            within(
                target,
                1,
                MAX_TDS_PPM,
                "target_tds_ppm must be between 1 and 2000",
            )?;
        }
        within(
            self.tolerance_ppm,
            1,
            200,
            "tolerance_ppm must be between 1 and 200",
        )?;
        within(
            self.tap_pulse_s,
            1,
            60,
            "tap_pulse_s must be between 1 and 60",
        )?;
        within(
            self.ro_pulse_s,
            10,
            1800,
            "ro_pulse_s must be between 10 and 1800",
        )?;
        within(self.mix_s, 10, 600, "mix_s must be between 10 and 600")?;
        within(
            self.max_duration_s,
            600,
            43_200,
            "max_duration_s must be between 600 and 43200",
        )?;
        within(
            self.inlet_max_on_s,
            600,
            14_400,
            "inlet_max_on_s must be between 600 and 14400",
        )?;
        within(
            self.inlet_rest_s,
            60,
            3600,
            "inlet_rest_s must be between 60 and 3600",
        )?;
        for flow in [self.flow_lph.ro, self.flow_lph.tap].into_iter().flatten() {
            within(
                flow,
                1,
                MAX_FLOW_LPH,
                "flow must be between 1 and 10000 L/h",
            )?;
        }
        if self.max_duration_ms() <= self.required_duration_ms() {
            return Err(
                "max_duration_s must exceed the overtime budget plus forced inlet rests and mixing between pulses",
            );
        }
        Ok(())
    }

    pub const fn overtime_ms(&self) -> u64 {
        self.empty_fill_s as u64 * 1000 * OVERTIME_PCT / 100
    }

    const fn max_duration_ms(&self) -> u64 {
        self.max_duration_s as u64 * 1000
    }

    fn forced_rests_ms(&self) -> u64 {
        let max_on_ms = self.inlet_max_on_s as u64 * 1000;
        self.overtime_ms()
            .checked_div(max_on_ms)
            .unwrap_or(0)
            .saturating_mul(self.inlet_rest_s as u64 * 1000)
    }

    fn pulse_cycles_ms(&self) -> u64 {
        if self.target_tds_ppm.is_none() {
            return 0;
        }
        let ro_pulse_ms = self.ro_pulse_s as u64 * 1000;
        let pulses = self.overtime_ms().div_ceil(ro_pulse_ms.max(1));
        2 * pulses.saturating_mul(self.mix_s as u64 * 1000 + TDS_WAIT_MS)
    }

    fn required_duration_ms(&self) -> u64 {
        self.overtime_ms()
            .saturating_add(self.forced_rests_ms())
            .saturating_add(self.pulse_cycles_ms())
    }

    pub const fn fill_plan(&self) -> FillPlan {
        FillPlan {
            target_tds_ppm: self.target_tds_ppm,
            tolerance_ppm: self.tolerance_ppm,
            tap_pulse_ms: self.tap_pulse_s as u64 * 1000,
            ro_pulse_ms: self.ro_pulse_s as u64 * 1000,
            mix_ms: self.mix_s as u64 * 1000,
            max_duration_ms: self.max_duration_ms(),
            overtime_ms: self.overtime_ms(),
        }
    }

    pub const fn duty(&self) -> DutyLimits {
        DutyLimits {
            max_on_ms: self.inlet_max_on_s as u64 * 1000,
            rest_ms: self.inlet_rest_s as u64 * 1000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct ReservoirSettingsPatch {
    #[serde(default)]
    pub auto_fill: Option<bool>,
    #[serde(default)]
    pub refill_debounce_s: Option<u32>,
    #[serde(default)]
    pub empty_fill_s: Option<u32>,
    #[serde(default, deserialize_with = "nullable")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub target_tds_ppm: Option<Option<u16>>,
    #[serde(default)]
    pub tolerance_ppm: Option<u16>,
    #[serde(default)]
    pub tap_pulse_s: Option<u16>,
    #[serde(default)]
    pub ro_pulse_s: Option<u16>,
    #[serde(default)]
    pub mix_s: Option<u16>,
    #[serde(default)]
    pub max_duration_s: Option<u32>,
    #[serde(default)]
    pub inlet_max_on_s: Option<u32>,
    #[serde(default)]
    pub inlet_rest_s: Option<u32>,
    #[serde(default)]
    pub flow_lph: Option<InletFlows>,
}

impl ReservoirSettingsPatch {
    pub fn merge_onto(self, base: &ReservoirSettings) -> ReservoirSettings {
        ReservoirSettings {
            auto_fill: self.auto_fill.unwrap_or(base.auto_fill),
            refill_debounce_s: self.refill_debounce_s.unwrap_or(base.refill_debounce_s),
            empty_fill_s: self.empty_fill_s.unwrap_or(base.empty_fill_s),
            target_tds_ppm: self.target_tds_ppm.unwrap_or(base.target_tds_ppm),
            tolerance_ppm: self.tolerance_ppm.unwrap_or(base.tolerance_ppm),
            tap_pulse_s: self.tap_pulse_s.unwrap_or(base.tap_pulse_s),
            ro_pulse_s: self.ro_pulse_s.unwrap_or(base.ro_pulse_s),
            mix_s: self.mix_s.unwrap_or(base.mix_s),
            max_duration_s: self.max_duration_s.unwrap_or(base.max_duration_s),
            inlet_max_on_s: self.inlet_max_on_s.unwrap_or(base.inlet_max_on_s),
            inlet_rest_s: self.inlet_rest_s.unwrap_or(base.inlet_rest_s),
            flow_lph: self.flow_lph.unwrap_or(base.flow_lph),
        }
    }
}

#[cfg(test)]
mod tests;
