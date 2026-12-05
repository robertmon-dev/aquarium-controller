use tokio::time::Instant;

use crate::domain::debug::{
    blocker, dependent, DebugBlockedDto, DebugBlocker, DebugConditions, DebugInterlocksDto,
    DebugOutput, DebugOutputDto, DebugStateDto, Running,
};
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;
use crate::ports::outbound::DebugHardware;

#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    level: u8,
    expires_at: Option<Instant>,
    fault: Option<&'static str>,
}

pub(super) struct Inner<W> {
    hardware: W,
    slots: [Slot; DebugOutput::COUNT],
    pub(super) interlocks: bool,
    pub(super) conditions: DebugConditions,
}

impl<W: DebugHardware> Inner<W> {
    pub(super) fn new(hardware: W) -> Self {
        Self {
            hardware,
            slots: [Slot::default(); DebugOutput::COUNT],
            interlocks: true,
            conditions: DebugConditions::unknown(),
        }
    }

    fn slot(&self, output: DebugOutput) -> &Slot {
        &self.slots[output.index()]
    }

    fn slot_mut(&mut self, output: DebugOutput) -> &mut Slot {
        &mut self.slots[output.index()]
    }

    fn is_on(&self, output: DebugOutput) -> bool {
        self.slot(output).level > 0
    }

    fn running(&self) -> Running {
        Running {
            return_pump: self.is_on(DebugOutput::Pump(PumpId::Return)),
            ro_valve: self.is_on(DebugOutput::Reservoir(ReservoirChannel::RoValve)),
        }
    }

    pub(super) fn blocker(&self, output: DebugOutput) -> Option<DebugBlocker> {
        if self.interlocks {
            blocker(output, &self.conditions, self.running())
        } else {
            None
        }
    }

    fn drive(&mut self, output: DebugOutput, level: u8) -> Result<(), &'static str> {
        match self.hardware.apply(output, level) {
            Ok(()) => {
                let slot = self.slot_mut(output);
                slot.level = level;
                slot.fault = None;
                if level == 0 {
                    slot.expires_at = None;
                }
                Ok(())
            }
            Err(reason) => {
                self.slot_mut(output).fault = Some(reason);
                Err(reason)
            }
        }
    }

    pub(super) fn switch_on(
        &mut self,
        output: DebugOutput,
        level: u8,
        expires_at: Instant,
    ) -> Result<(), &'static str> {
        if let Err(reason) = self.drive(output, level) {
            if let Err(off) = self.switch_off(output) {
                tracing::warn!(
                    output = output.id(),
                    reason = off,
                    "debug switch-off after a failed switch-on failed"
                );
            }
            self.slot_mut(output).fault = Some(reason);
            return Err(reason);
        }
        self.slot_mut(output).expires_at = Some(expires_at);
        Ok(())
    }

    pub(super) fn switch_off(&mut self, output: DebugOutput) -> Result<(), &'static str> {
        let mut first_error = None;
        if self.interlocks {
            for follower in dependent(output) {
                if self.is_on(*follower) {
                    if let Err(reason) = self.switch_off(*follower) {
                        tracing::warn!(
                            output = follower.id(),
                            reason,
                            "debug dependent switch-off failed"
                        );
                        first_error.get_or_insert(reason);
                    }
                }
            }
        }
        if let Err(reason) = self.drive(output, 0) {
            first_error.get_or_insert(reason);
        }
        first_error.map_or(Ok(()), Err)
    }

    pub(super) fn expire(&mut self, now: Instant) {
        for output in DebugOutput::ALL {
            let slot = self.slot(output);
            let due = slot.level > 0 && slot.expires_at.is_some_and(|at| now >= at);
            if due {
                if let Err(reason) = self.switch_off(output) {
                    tracing::warn!(output = output.id(), reason, "debug auto-off failed");
                }
            }
        }
    }

    pub(super) fn enforce(&mut self) {
        if !self.interlocks {
            return;
        }
        for output in DebugOutput::ALL {
            if self.is_on(output) && self.blocker(output).is_some() {
                if let Err(reason) = self.switch_off(output) {
                    tracing::warn!(
                        output = output.id(),
                        reason,
                        "debug interlock switch-off failed"
                    );
                }
            }
        }
    }

    pub(super) fn all_off(&mut self) -> Result<(), &'static str> {
        let mut first_error = None;
        for output in DebugOutput::ALL.into_iter().rev() {
            if let Err(reason) = self.drive(output, 0) {
                first_error.get_or_insert(reason);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    pub(super) fn state(&self, now: Instant) -> DebugStateDto {
        let outputs = DebugOutput::ALL
            .into_iter()
            .map(|output| {
                let slot = self.slot(output);
                DebugOutputDto {
                    group: output.group(),
                    id: output.id(),
                    on: slot.level > 0,
                    duty_percent: output.is_pwm().then_some(slot.level),
                    remaining_s: slot.expires_at.filter(|_| slot.level > 0).map(|at| {
                        at.saturating_duration_since(now).as_millis().div_ceil(1000) as u32
                    }),
                    fault: slot.fault,
                }
            })
            .collect();

        let blocked = DebugOutput::ALL
            .into_iter()
            .filter_map(|output| {
                self.blocker(output).map(|reason| DebugBlockedDto {
                    group: output.group(),
                    id: output.id(),
                    reason,
                })
            })
            .collect();

        DebugStateDto {
            interlocks: DebugInterlocksDto {
                enabled: self.interlocks,
                blocked,
            },
            outputs,
        }
    }
}
