use core::time::Duration;

use tokio::time::Instant;

use super::fake::FakeMcp23017;
use super::*;
use crate::domain::water::{ExpanderState, ExpanderStatus, WaterLevelRole};
use crate::ports::outbound::water_level::{PinsFault, WaterLevelPins};

const CONFIG: ExpanderConfig = ExpanderConfig::new(0x7F7F, 0x7F7F);
const RETRY_MIN: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_millis(100);
const PINS: [u8; WaterLevelRole::COUNT] = [0, 1, 2, 3, 4, 5, 6, 8];

fn expander(chip: &FakeMcp23017, now: Instant) -> Expander<FakeMcp23017> {
    Expander::new(chip.clone(), CONFIG, RETRY_MIN, RETRY_MAX, now)
}

fn status(state: ExpanderState, restores: u32) -> ExpanderStatus {
    ExpanderStatus { state, restores }
}

#[test]
#[should_panic(expected = "output-only")]
fn output_only_pins_cannot_be_inputs() {
    let inputs = 1_u16 << 7;
    let _ = ExpanderConfig::new(inputs, 0);
}

#[test]
fn a_configuration_keeps_its_masks() {
    let config = ExpanderConfig::new(0x7F7F, 0x7F7F);

    assert_eq!(config.inputs(), 0x7F7F);
    assert_eq!(config.pullups(), 0x7F7F);
}

#[test]
fn creating_the_expander_touches_no_register() {
    let chip = FakeMcp23017::new();
    let expander = expander(&chip, Instant::now());

    assert_eq!(chip.transactions(), 0);
    assert_eq!(expander.status(), status(ExpanderState::Unreachable, 0));
}

#[test]
fn a_missing_chip_is_retried_with_a_growing_interval() {
    let chip = FakeMcp23017::new();
    chip.unplug();
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);

    let mut attempts = Vec::new();
    for step in 0..300_u32 {
        let before = chip.transactions();
        let now = t0 + TICK * step;
        assert_eq!(expander.read_inputs(now), Err(ExpanderFault::Unavailable));
        if chip.transactions() > before {
            attempts.push(now - t0);
        }
    }

    let expected: Vec<Duration> = [0, 1, 3, 7, 15, 25]
        .into_iter()
        .map(Duration::from_secs)
        .collect();
    assert_eq!(attempts, expected);
    assert_eq!(expander.status(), status(ExpanderState::Unreachable, 0));
}

#[test]
fn a_chip_that_appears_later_is_configured_on_the_next_attempt() {
    let chip = FakeMcp23017::new();
    chip.unplug();
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert_eq!(expander.read_inputs(t0), Err(ExpanderFault::Unavailable));

    chip.plug();
    chip.set_inputs(0x1234);
    let before = chip.transactions();
    assert_eq!(
        expander.read_inputs(t0 + Duration::from_millis(500)),
        Err(ExpanderFault::Unavailable)
    );
    assert_eq!(
        chip.transactions(),
        before,
        "no bus traffic before the retry is due"
    );

    assert_eq!(expander.read_inputs(t0 + RETRY_MIN), Ok(0x1234));
    assert_eq!(expander.status(), status(ExpanderState::Ready, 0));
    assert_eq!(chip.word(IODIR), 0x7F7F);
    assert_eq!(chip.word(GPPU), 0x7F7F);
    assert_eq!(chip.word(OLAT), 0x0000);
}

#[test]
fn a_chip_configured_before_a_controller_restart_is_not_rewritten() {
    let chip = FakeMcp23017::configured(CONFIG);
    chip.set_inputs(0x00FF);
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);

    assert_eq!(expander.read_inputs(t0), Ok(0x007F));
    assert_eq!(chip.transactions(), 1);
    assert_eq!(chip.writes(), 0);
    assert_eq!(expander.status(), status(ExpanderState::Ready, 0));
}

#[test]
fn a_reset_while_running_is_restored_once_and_its_bits_are_dropped() {
    let chip = FakeMcp23017::new();
    chip.set_inputs(0xFFFF);
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert_eq!(expander.read_inputs(t0), Ok(0x7F7F));

    chip.power_on_reset();
    chip.set_inputs(0x0000);
    assert_eq!(expander.read_inputs(t0 + TICK), Err(ExpanderFault::Reset));
    assert_eq!(expander.status(), status(ExpanderState::Ready, 1));
    assert_eq!(chip.word(IODIR), 0x7F7F);
    assert_eq!(chip.word(GPPU), 0x7F7F);

    chip.set_inputs(0xFFFF);
    assert_eq!(expander.read_inputs(t0 + TICK * 2), Ok(0x7F7F));
    assert_eq!(expander.status(), status(ExpanderState::Ready, 1));
}

#[test]
fn a_power_loss_of_the_module_counts_as_a_restore() {
    let chip = FakeMcp23017::new();
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert!(expander.read_inputs(t0).is_ok());

    chip.unplug();
    assert_eq!(
        expander.read_inputs(t0 + TICK),
        Err(ExpanderFault::Unavailable)
    );
    assert_eq!(expander.status(), status(ExpanderState::Unreachable, 0));

    chip.power_on_reset();
    chip.plug();
    assert_eq!(
        expander.read_inputs(t0 + TICK * 2),
        Err(ExpanderFault::Reset)
    );
    assert_eq!(expander.status(), status(ExpanderState::Ready, 1));
}

#[test]
fn a_chip_that_ignores_writes_is_rejected_and_retried_later() {
    let chip = FakeMcp23017::new();
    chip.ignore_writes(true);
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);

    assert_eq!(expander.read_inputs(t0), Err(ExpanderFault::Unavailable));
    assert_eq!(expander.status(), status(ExpanderState::Rejected, 0));

    let before = chip.transactions();
    assert_eq!(
        expander.read_inputs(t0 + Duration::from_millis(500)),
        Err(ExpanderFault::Unavailable)
    );
    assert_eq!(chip.transactions(), before);

    chip.ignore_writes(false);
    assert!(expander.read_inputs(t0 + RETRY_MIN).is_ok());
    assert_eq!(expander.status(), status(ExpanderState::Ready, 0));
}

#[test]
fn a_single_bus_error_costs_one_read_and_no_restore() {
    let chip = FakeMcp23017::new();
    chip.set_inputs(0xFFFF);
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert!(expander.read_inputs(t0).is_ok());
    let writes = chip.writes();

    chip.fail_next(1);
    assert_eq!(
        expander.read_inputs(t0 + TICK),
        Err(ExpanderFault::Unavailable)
    );
    assert_eq!(expander.read_inputs(t0 + TICK * 2), Ok(0x7F7F));
    assert_eq!(
        chip.writes(),
        writes,
        "matching registers are not rewritten"
    );
    assert_eq!(expander.status(), status(ExpanderState::Ready, 0));
}

#[test]
fn a_foreign_polarity_is_cleared_on_the_first_attempt() {
    let chip = FakeMcp23017::new();
    chip.poke(IPOL, 0x7F7F);
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);

    assert!(expander.read_inputs(t0).is_ok());
    assert_eq!(chip.word(IPOL), 0);
    assert_eq!(expander.status(), status(ExpanderState::Ready, 0));
}

#[test]
fn a_polarity_change_while_running_counts_as_a_reset() {
    let chip = FakeMcp23017::new();
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert!(expander.read_inputs(t0).is_ok());

    chip.poke(IPOL, 0x7F7F);
    assert_eq!(expander.read_inputs(t0 + TICK), Err(ExpanderFault::Reset));
    assert_eq!(chip.word(IPOL), 0);
    assert_eq!(expander.status(), status(ExpanderState::Ready, 1));
}

#[test]
fn output_pins_never_leave_the_expander() {
    let chip = FakeMcp23017::new();
    chip.set_inputs(0xFFFF);
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);

    assert_eq!(expander.read_inputs(t0), Ok(0x7F7F));
}

#[test]
fn the_state_follows_unreachable_rejected_unreachable() {
    let chip = FakeMcp23017::new();
    chip.unplug();
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert!(expander.read_inputs(t0).is_err());
    assert_eq!(expander.status(), status(ExpanderState::Unreachable, 0));

    chip.plug();
    chip.ignore_writes(true);
    assert!(expander.read_inputs(t0 + RETRY_MIN).is_err());
    assert_eq!(expander.status(), status(ExpanderState::Rejected, 0));

    chip.unplug();
    assert!(expander.read_inputs(t0 + RETRY_MIN * 3).is_err());
    assert_eq!(expander.status(), status(ExpanderState::Unreachable, 0));
}

#[test]
fn a_configured_chip_that_starts_rejecting_is_restored_once_it_accepts_again() {
    let chip = FakeMcp23017::new();
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert!(expander.read_inputs(t0).is_ok());

    chip.power_on_reset();
    chip.ignore_writes(true);
    assert_eq!(
        expander.read_inputs(t0 + TICK),
        Err(ExpanderFault::Unavailable)
    );
    assert_eq!(expander.status(), status(ExpanderState::Rejected, 0));

    chip.ignore_writes(false);
    assert_eq!(
        expander.read_inputs(t0 + TICK + RETRY_MIN),
        Err(ExpanderFault::Reset)
    );
    assert_eq!(expander.status(), status(ExpanderState::Ready, 1));
}

#[test]
fn a_failed_restore_write_is_retried_and_still_counted() {
    let chip = FakeMcp23017::new();
    let t0 = Instant::now();
    let mut expander = expander(&chip, t0);
    assert!(expander.read_inputs(t0).is_ok());

    chip.power_on_reset();
    chip.fail_after(1, 1);
    assert_eq!(
        expander.read_inputs(t0 + TICK),
        Err(ExpanderFault::Unavailable)
    );
    assert_eq!(expander.status(), status(ExpanderState::Unreachable, 0));

    assert_eq!(
        expander.read_inputs(t0 + TICK + RETRY_MIN),
        Err(ExpanderFault::Reset)
    );
    assert_eq!(expander.status(), status(ExpanderState::Ready, 1));
}

#[test]
fn level_pins_map_each_role_to_its_expander_pin() {
    let chip = FakeMcp23017::new();
    chip.set_inputs((1 << 8) | (1 << 2));
    let t0 = Instant::now();
    let mut pins = LevelPins::new(expander(&chip, t0), PINS);

    let raw = pins.read_raw(t0).expect("reads");

    for (role, high) in raw {
        let expected = matches!(
            role,
            WaterLevelRole::ReservoirFull | WaterLevelRole::SumpPump
        );
        assert_eq!(high, expected, "{role:?}");
    }
    assert_eq!(pins.expander(), Some(status(ExpanderState::Ready, 0)));
}

#[test]
fn level_pins_pass_a_reset_on() {
    let chip = FakeMcp23017::new();
    let t0 = Instant::now();
    let mut pins = LevelPins::new(expander(&chip, t0), PINS);
    assert!(pins.read_raw(t0).is_ok());

    chip.power_on_reset();
    assert_eq!(pins.read_raw(t0 + TICK).err(), Some(PinsFault::Reset));
}

#[test]
#[should_panic(expected = "not an input")]
fn level_pins_reject_a_pin_outside_the_input_mask() {
    let chip = FakeMcp23017::new();
    let mut pins = PINS;
    pins[0] = 7;
    LevelPins::new(expander(&chip, Instant::now()), pins);
}
