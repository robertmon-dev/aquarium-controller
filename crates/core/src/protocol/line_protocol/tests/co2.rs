use super::*;
use crate::domain::co2::Co2Fault;

fn co2_line(dto: &TankTelemetryDto) -> Option<String> {
    lines(dto)
        .into_iter()
        .find(|line| line.starts_with("aquarium_co2 "))
}

#[test]
fn ph_and_electrode_health_are_exported_without_a_target() {
    let mut dto = populated();
    dto.co2.current_ph = Some(6.85);
    dto.co2.ph_electrode_health = Some(0.94);

    assert_eq!(
        co2_line(&dto).as_deref(),
        Some("aquarium_co2 ph=6.85,electrode_health=0.94 1750000000")
    );
}

#[test]
fn an_absent_ph_reading_omits_the_field() {
    let mut dto = populated();
    dto.co2.current_ph = None;
    dto.co2.ph_electrode_health = Some(0.94);

    let encoded = encode(&dto).expect("encodes");

    assert!(!encoded.contains("ph="), "got: {encoded}");
    assert!(encoded.contains("electrode_health=0.94"), "got: {encoded}");
}

#[test]
fn a_running_co2_loop_writes_the_valve_lock_latch_and_fault() {
    let mut dto = populated();
    dto.co2.current_ph = Some(6.85);
    dto.co2.ph_electrode_health = Some(0.94);
    dto.co2.available = true;
    dto.co2.solenoid_open = true;
    dto.co2.manual_lock = false;
    dto.co2.ph_latched = true;

    assert_eq!(
        co2_line(&dto).as_deref(),
        Some(
            "aquarium_co2 ph=6.85,electrode_health=0.94,solenoid_open=true,manual_lock=false,ph_latched=true,fault=false 1750000000"
        )
    );
}

#[test]
fn the_valve_state_is_written_without_a_probe() {
    let mut dto = populated();
    dto.co2.available = true;
    dto.co2.manual_lock = true;

    assert_eq!(
        co2_line(&dto).as_deref(),
        Some(
            "aquarium_co2 solenoid_open=false,manual_lock=true,ph_latched=false,fault=false 1750000000"
        )
    );
}

#[test]
fn a_valve_that_reports_an_output_error_is_written_as_a_fault() {
    let mut dto = populated();
    dto.co2.available = true;
    dto.co2.solenoid_open = true;
    dto.co2.fault = Some(Co2Fault::OutputError);

    assert_eq!(
        co2_line(&dto).as_deref(),
        Some(
            "aquarium_co2 solenoid_open=true,manual_lock=false,ph_latched=false,fault=true 1750000000"
        )
    );
}

#[test]
fn an_unavailable_co2_loop_writes_no_valve_fields() {
    let mut dto = populated();
    dto.co2.current_ph = Some(6.85);
    dto.co2.solenoid_open = true;
    dto.co2.manual_lock = true;
    dto.co2.ph_latched = true;
    dto.co2.fault = Some(Co2Fault::OutputError);

    let line = co2_line(&dto).expect("a co2 line");

    for field in [
        "solenoid_open",
        "manual_lock",
        "ph_latched",
        "fault",
        "ph_target",
    ] {
        assert!(!line.contains(field), "{field} in: {line}");
    }
}

#[test]
fn no_probe_and_no_co2_loop_write_no_co2_line() {
    assert_eq!(co2_line(&populated()), None);
}
