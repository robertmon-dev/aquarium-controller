use std::sync::Arc;

use tokio::time::Instant;

use super::fixtures::{service_on, FakeValve, TestService, HEALTHY, NIGHT_IN_JUNE, NOON_IN_JUNE};
use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::application::co2::Co2Controller;
use crate::domain::co2::{Co2Conditions, Co2Fault, Co2Reason, Co2Window, LocalTime};

type Controller = Co2Controller<FakeValve, VolatileCo2Store>;

const JUNE: Co2Window = Co2Window {
    opens_at_min: 210,
    closes_at_min: 1190,
};

const LEAK: Co2Conditions = Co2Conditions {
    leak: true,
    ..HEALTHY
};

fn subject() -> (Controller, FakeValve, Arc<TestService>) {
    let valve = FakeValve::default();
    let service = service_on(&VolatileCo2Store::default());

    (
        Co2Controller::new(valve.clone(), Arc::clone(&service)),
        valve,
        service,
    )
}

#[tokio::test(start_paused = true)]
async fn the_first_tick_drives_the_valve_even_when_it_stays_closed() {
    let (mut controller, valve, service) = subject();

    assert!(controller.tick(Some(NOON_IN_JUNE), Instant::now()));

    assert_eq!(valve.writes(), vec![false]);
    let status = service.status();
    assert!(!status.open);
    assert_eq!(status.reason, Some(Co2Reason::SnapshotStale));
    assert_eq!(status.window, Some(JUNE));
    assert_eq!(status.fault, None);
}

#[tokio::test(start_paused = true)]
async fn the_valve_is_written_only_when_the_decision_changes() {
    let (mut controller, valve, service) = subject();
    service.observe_fresh(HEALTHY, Instant::now(), None);

    assert!(controller.tick(Some(NOON_IN_JUNE), Instant::now()));
    assert!(!controller.tick(Some(NOON_IN_JUNE), Instant::now()));
    assert_eq!(valve.writes(), vec![true]);
    assert!(service.status().open);

    service.observe_fresh(LEAK, Instant::now(), None);
    assert!(controller.tick(Some(NOON_IN_JUNE), Instant::now()));

    assert_eq!(valve.writes(), vec![true, false]);
    assert_eq!(service.status().reason, Some(Co2Reason::Leak));
}

#[tokio::test(start_paused = true)]
async fn a_new_reason_or_window_is_reported_without_touching_the_valve() {
    let (mut controller, valve, service) = subject();
    service.observe_fresh(HEALTHY, Instant::now(), None);
    controller.tick(Some(NIGHT_IN_JUNE), Instant::now());
    assert_eq!(service.status().reason, Some(Co2Reason::OutsideWindow));

    assert!(controller.tick(None, Instant::now()));

    assert_eq!(valve.writes(), vec![false]);
    let status = service.status();
    assert_eq!(status.reason, Some(Co2Reason::TimeUnavailable));
    assert_eq!(status.window, None);
}

#[tokio::test(start_paused = true)]
async fn a_month_outside_the_calendar_reports_no_window() {
    let (mut controller, valve, service) = subject();
    service.observe_fresh(HEALTHY, Instant::now(), None);
    controller.tick(Some(NOON_IN_JUNE), Instant::now());
    assert_eq!(service.status().window, Some(JUNE));

    for month in [0, 13] {
        controller.tick(Some(LocalTime { minute: 720, month }), Instant::now());

        let status = service.status();
        assert!(!valve.is_open());
        assert_eq!(status.reason, Some(Co2Reason::TimeUnavailable));
        assert_eq!(status.window, None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_open_closes_the_valve_reports_an_output_error_and_retries() {
    let (mut controller, valve, service) = subject();
    service.observe_fresh(HEALTHY, Instant::now(), None);
    valve.refuse_open(true);

    controller.tick(Some(NOON_IN_JUNE), Instant::now());

    assert_eq!(valve.writes(), vec![true, false]);
    let status = service.status();
    assert!(!status.open);
    assert_eq!(status.fault, Some(Co2Fault::OutputError));
    assert!(!controller.retrying());

    assert!(!controller.tick(Some(NOON_IN_JUNE), Instant::now()));
    assert_eq!(valve.writes(), vec![true, false, true, false]);

    valve.refuse_open(false);
    assert!(controller.tick(Some(NOON_IN_JUNE), Instant::now()));

    assert!(valve.is_open());
    let status = service.status();
    assert!(status.open);
    assert_eq!(status.fault, None);
}

#[tokio::test(start_paused = true)]
async fn a_refused_open_stops_being_a_fault_once_the_valve_should_stay_closed() {
    let (mut controller, valve, service) = subject();
    service.observe_fresh(HEALTHY, Instant::now(), None);
    valve.refuse_open(true);
    controller.tick(Some(NOON_IN_JUNE), Instant::now());
    controller.tick(Some(NOON_IN_JUNE), Instant::now());
    assert_eq!(service.status().fault, Some(Co2Fault::OutputError));

    assert!(controller.tick(Some(NIGHT_IN_JUNE), Instant::now()));

    assert_eq!(valve.writes(), vec![true, false, true, false]);
    let status = service.status();
    assert!(!status.open);
    assert_eq!(status.reason, Some(Co2Reason::OutsideWindow));
    assert_eq!(status.fault, None);
    assert!(!controller.tick(Some(NIGHT_IN_JUNE), Instant::now()));
}

#[tokio::test(start_paused = true)]
async fn a_refused_close_reports_the_valve_possibly_open_and_retries_every_tick() {
    let (mut controller, valve, service) = subject();
    service.observe_fresh(HEALTHY, Instant::now(), None);
    controller.tick(Some(NOON_IN_JUNE), Instant::now());
    valve.refuse_close(true);
    service.observe_fresh(LEAK, Instant::now(), None);

    assert!(controller.tick(Some(NOON_IN_JUNE), Instant::now()));

    assert!(valve.is_open());
    let status = service.status();
    assert!(status.open);
    assert_eq!(status.reason, Some(Co2Reason::Leak));
    assert_eq!(status.fault, Some(Co2Fault::OutputError));
    assert!(controller.retrying());

    assert!(!controller.tick(Some(NOON_IN_JUNE), Instant::now()));
    assert_eq!(valve.writes(), vec![true, false, false]);

    valve.refuse_close(false);
    assert!(controller.tick(Some(NOON_IN_JUNE), Instant::now()));

    assert!(!valve.is_open());
    assert!(!controller.retrying());
    let status = service.status();
    assert!(!status.open);
    assert_eq!(status.fault, None);
}

#[tokio::test(start_paused = true)]
async fn a_failed_first_close_counts_as_possibly_open() {
    let (mut controller, valve, service) = subject();
    valve.refuse_close(true);

    controller.tick(Some(NOON_IN_JUNE), Instant::now());

    let status = service.status();
    assert!(status.open);
    assert_eq!(status.fault, Some(Co2Fault::OutputError));
    assert!(controller.retrying());
}

#[tokio::test(start_paused = true)]
async fn when_neither_open_nor_close_works_the_valve_counts_as_possibly_open() {
    let (mut controller, valve, service) = subject();
    service.observe_fresh(HEALTHY, Instant::now(), None);
    valve.refuse_open(true);
    valve.refuse_close(true);

    controller.tick(Some(NOON_IN_JUNE), Instant::now());

    assert_eq!(valve.writes(), vec![true, false]);
    let status = service.status();
    assert!(status.open);
    assert_eq!(status.fault, Some(Co2Fault::OutputError));
    assert!(controller.retrying());
}
