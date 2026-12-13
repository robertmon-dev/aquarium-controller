use crate::domain::floats::FloatConditions;
use crate::domain::pump::fixtures::*;
use crate::domain::pump::*;

#[test]
fn a_top_off_is_a_single_refilling_phase() {
    let mut operation = Operation::start(OperationPlan::top_off(3), Some(100));

    assert_eq!(operation.phase, Phase::Refilling);
    assert_eq!(operation.remaining_s(), 3);
    assert_eq!(run(&mut operation, 2, HEALTHY), Step::Continue);
    assert_eq!(
        operation.advance(SECOND, SECOND, Some(HEALTHY)),
        Step::Finished(OperationResult::Completed)
    );

    let record = operation.record(OperationResult::Completed);
    assert_eq!(record.kind, OperationKind::TopOff);
    assert_eq!(record.started_at, Some(100));
    assert_eq!(
        (record.drain_ran_s, record.settle_ran_s, record.refill_ran_s),
        (0, 0, 3)
    );
    assert!(!record.resumed);
}

#[test]
fn a_top_off_stops_on_a_confirmed_overflow_at_once() {
    let mut overflow = Operation::start(OperationPlan::top_off(60), None);
    assert_eq!(
        overflow.advance(
            SECOND,
            SECOND,
            Some(LevelConditions {
                tank_overflow: true,
                ..HEALTHY
            })
        ),
        Step::Finished(OperationResult::Overflow)
    );
}

#[test]
fn a_full_sump_ends_the_refill_but_not_the_drain() {
    let full = LevelConditions {
        sump_full: true,
        ..HEALTHY
    };

    let mut top_off = Operation::start(OperationPlan::top_off(60), None);
    assert_eq!(
        top_off.advance(0, 0, Some(full)),
        Step::Finished(OperationResult::SumpFull)
    );

    let mut draining = Operation::start(plan(60, 0, 60), None);
    assert_eq!(draining.advance(SECOND, SECOND, Some(full)), Step::Continue);
}

#[test]
fn a_full_sump_ends_a_water_change_refill_only_after_the_makeup_ran() {
    let full = LevelConditions {
        sump_full: true,
        ..HEALTHY
    };
    let mut operation = Operation::start(plan(1, 0, 60), None);
    run(&mut operation, 1, full);
    run(&mut operation, 1, full);
    assert_eq!(operation.phase, Phase::Refilling);

    for _ in 0..5 {
        assert_eq!(operation.advance(0, 0, Some(full)), Step::Continue);
    }
    assert_eq!(operation.ran_s(Phase::Refilling), 0);

    assert_eq!(
        operation.advance(SECOND, SECOND, Some(HEALTHY)),
        Step::Continue
    );
    assert_eq!(
        operation.advance(0, 0, Some(full)),
        Step::Finished(OperationResult::SumpFull)
    );
}

#[test]
fn the_refill_budget_is_twice_the_refill_or_five_minutes_more() {
    assert_eq!(refill_timeout_s(1), 301);
    assert_eq!(refill_timeout_s(60), 360);
    assert_eq!(refill_timeout_s(300), 600);
    assert_eq!(refill_timeout_s(420), 840);
    assert_eq!(refill_timeout_s(MAX_REFILL_S), 1800);
}

#[test]
fn a_stalled_water_change_refill_times_out_on_wall_time() {
    let full = LevelConditions {
        sump_full: true,
        ..HEALTHY
    };
    let mut operation = Operation::start(plan(10, 30, 60), None);
    run(&mut operation, 10, HEALTHY);
    run(&mut operation, 30, HEALTHY);
    assert_eq!(operation.phase, Phase::Refilling);
    assert_eq!(operation.refill_wall_ms, 0);

    for _ in 0..360 {
        assert_eq!(operation.advance(0, SECOND, Some(full)), Step::Continue);
    }
    assert_eq!(operation.ran_s(Phase::Refilling), 0);
    assert_eq!(operation.refill_wall_ms, 360 * SECOND);

    assert_eq!(
        operation.advance(0, SECOND, Some(full)),
        Step::Finished(OperationResult::RefillTimeout)
    );
    assert_eq!(
        operation.record(OperationResult::RefillTimeout).result,
        OperationResult::RefillTimeout
    );
}

#[test]
fn a_stalled_top_off_times_out_on_wall_time() {
    let mut operation = Operation::start(OperationPlan::top_off(600), None);

    assert_eq!(
        operation.advance(0, 1200 * SECOND, Some(HEALTHY)),
        Step::Continue
    );
    assert_eq!(
        operation.advance(0, 1, Some(HEALTHY)),
        Step::Finished(OperationResult::RefillTimeout)
    );
}

#[test]
fn wall_time_counts_only_while_refilling() {
    let mut operation = Operation::start(plan(2, 2, 60), None);

    assert_eq!(
        operation.advance(0, 300 * SECOND, Some(HEALTHY)),
        Step::Continue
    );
    assert_eq!(operation.refill_wall_ms, 0);
    run(&mut operation, 2, HEALTHY);
    assert_eq!(operation.phase, Phase::Settling);
    assert_eq!(
        operation.advance(2 * SECOND, 2 * SECOND, Some(HEALTHY)),
        Step::PhaseChanged
    );
    assert_eq!(operation.phase, Phase::Refilling);
    assert_eq!(operation.refill_wall_ms, 0);
}

#[test]
fn a_finished_refill_completes_before_the_budget_is_checked() {
    let mut operation = Operation::start(OperationPlan::top_off(60), None);

    assert_eq!(
        operation.advance(60 * SECOND, 400 * SECOND, Some(HEALTHY)),
        Step::Finished(OperationResult::Completed)
    );
}

#[test]
fn resuming_keeps_the_refill_wall_time() {
    let mut operation = Operation::start(OperationPlan::top_off(60), None);
    operation.advance(0, 300 * SECOND, Some(HEALTHY));

    operation.resume();

    assert_eq!(operation.refill_wall_ms, 300 * SECOND);
    assert_eq!(
        operation.advance(0, 61 * SECOND, Some(HEALTHY)),
        Step::Finished(OperationResult::RefillTimeout)
    );
}

#[test]
fn a_checkpoint_without_refill_wall_time_loads_as_zero() {
    let mut operation = Operation::start(OperationPlan::top_off(60), Some(42));
    operation.advance(4200, 4200, Some(HEALTHY));
    let mut json = serde_json::to_value(Checkpoint {
        operation,
        checkpoint_at: Some(50),
    })
    .expect("encode");
    json["operation"]
        .as_object_mut()
        .expect("operation object")
        .remove("refill_wall_ms")
        .expect("refill_wall_ms stored");

    let decoded: Checkpoint = serde_json::from_value(json).expect("decode");

    assert_eq!(decoded.operation.refill_wall_ms, 0);
    assert_eq!(decoded.operation.ran_ms[Phase::Refilling.index()], 4200);
}

#[test]
fn a_drain_that_never_runs_times_out_on_wall_time() {
    let mut operation = Operation::start(plan(60, 2, 60), None);

    assert_eq!(
        operation.advance(0, u64::from(phase_timeout_s(60)) * SECOND, Some(HEALTHY)),
        Step::Continue
    );
    assert_eq!(
        operation.advance(0, 1, Some(HEALTHY)),
        Step::Finished(OperationResult::DrainTimeout)
    );
    assert_eq!(
        operation.record(OperationResult::DrainTimeout).drain_ran_s,
        0
    );
}

#[test]
fn a_running_drain_settles_before_the_wall_time_budget() {
    let mut operation = Operation::start(plan(600, 2, 60), None);

    assert_eq!(
        operation.advance(599 * SECOND, 599 * SECOND, Some(HEALTHY)),
        Step::Continue
    );
    assert_eq!(
        operation.advance(SECOND, 700 * SECOND, Some(HEALTHY)),
        Step::PhaseChanged
    );
    assert_eq!(operation.phase, Phase::Settling);
}

#[test]
fn a_checkpoint_without_drain_wall_time_loads_as_zero() {
    let mut operation = Operation::start(plan(60, 2, 60), Some(42));
    operation.advance(4200, 4200, Some(HEALTHY));
    let mut json = serde_json::to_value(Checkpoint {
        operation,
        checkpoint_at: Some(50),
    })
    .expect("encode");
    json["operation"]
        .as_object_mut()
        .expect("operation object")
        .remove("drain_wall_ms")
        .expect("drain_wall_ms stored");

    let decoded: Checkpoint = serde_json::from_value(json).expect("decode");

    assert_eq!(decoded.operation.drain_wall_ms, 0);
    assert_eq!(decoded.operation.ran_ms[Phase::Draining.index()], 4200);
}

#[test]
fn a_water_change_drains_settles_and_refills() {
    let mut operation = Operation::start(plan(3, 2, 4), Some(1));
    assert_eq!(operation.phase, Phase::Draining);

    assert_eq!(run(&mut operation, 3, HEALTHY), Step::PhaseChanged);
    assert_eq!(operation.phase, Phase::Settling);

    assert_eq!(run(&mut operation, 2, HEALTHY), Step::PhaseChanged);
    assert_eq!(operation.phase, Phase::Refilling);

    assert_eq!(
        run(&mut operation, 4, HEALTHY),
        Step::Finished(OperationResult::Completed)
    );

    let record = operation.record(OperationResult::Completed);
    assert_eq!(
        (record.drain_ran_s, record.settle_ran_s, record.refill_ran_s),
        (3, 2, 4)
    );
}

#[test]
fn a_low_sump_does_not_end_the_drain() {
    let low = LevelConditions {
        sump_low: true,
        ..HEALTHY
    };
    let mut operation = Operation::start(plan(60, 30, 60), None);

    assert_eq!(run(&mut operation, 59, low), Step::Continue);
    assert_eq!(operation.phase, Phase::Draining);
    assert_eq!(
        operation.advance(SECOND, SECOND, Some(low)),
        Step::PhaseChanged
    );
    assert_eq!(operation.phase, Phase::Settling);
    assert_eq!(operation.ran_s(Phase::Draining), 60);
}

#[test]
fn a_gap_in_the_levels_aborts_only_when_it_lasts() {
    let mut operation = Operation::start(plan(60, 30, 60), None);
    for _ in 1..DOUBT_LIMIT_S {
        assert_eq!(operation.advance(0, SECOND, None), Step::Continue);
    }
    assert_eq!(run(&mut operation, 1, HEALTHY), Step::Continue);

    for _ in 1..DOUBT_LIMIT_S {
        assert_eq!(operation.advance(0, SECOND, None), Step::Continue);
    }
    assert_eq!(
        operation.advance(0, SECOND, None),
        Step::Finished(OperationResult::Aborted)
    );
}

#[test]
fn a_doubtful_reading_ends_a_refill_only_when_it_lasts() {
    for (doubtful, result) in [
        (
            LevelConditions {
                reservoir_empty: true,
                ..HEALTHY
            },
            OperationResult::ReservoirEmpty,
        ),
        (
            LevelConditions {
                sump_high: true,
                high_unconfirmed: true,
                ..HEALTHY
            },
            OperationResult::Overflow,
        ),
        (
            LevelConditions {
                tank_overflow: true,
                high_unconfirmed: true,
                ..HEALTHY
            },
            OperationResult::Overflow,
        ),
        (
            LevelConditions {
                sump_full: true,
                refill_stop_implausible: true,
                ..HEALTHY
            },
            OperationResult::Aborted,
        ),
    ] {
        let mut operation = Operation::start(OperationPlan::top_off(600), None);
        let limit = u64::from(DOUBT_LIMIT_S);
        assert_eq!(run(&mut operation, limit - 1, doubtful), Step::Continue);
        assert_eq!(run(&mut operation, 1, HEALTHY), Step::Continue);
        assert_eq!(run(&mut operation, limit - 1, doubtful), Step::Continue);
        assert_eq!(run(&mut operation, 1, doubtful), Step::Finished(result));
    }
}

#[test]
fn remaining_time_rounds_up() {
    let mut operation = Operation::start(plan(10, 0, 10), None);
    operation.advance(1500, 1500, Some(HEALTHY));

    assert_eq!(operation.remaining_s(), 9);
}

#[test]
fn a_high_sump_ends_any_refill_with_an_overflow() {
    let high = LevelConditions {
        sump_high: true,
        ..HEALTHY
    };

    let mut top_off = Operation::start(OperationPlan::top_off(60), None);
    assert_eq!(
        top_off.advance(0, 0, Some(high)),
        Step::Finished(OperationResult::Overflow)
    );

    let mut change = Operation::start(plan(1, 0, 60), None);
    assert_eq!(
        change.advance(SECOND, SECOND, Some(high)),
        Step::PhaseChanged
    );
    assert_eq!(change.advance(0, 0, Some(high)), Step::PhaseChanged);
    assert_eq!(
        change.advance(0, 0, Some(high)),
        Step::Finished(OperationResult::Overflow)
    );

    let mut armed = Operation::start(OperationPlan::top_off(60), None);
    assert_eq!(
        armed.advance(
            0,
            0,
            Some(LevelConditions {
                sump_full: true,
                ..high
            })
        ),
        Step::Finished(OperationResult::SumpFull)
    );
}

#[test]
fn a_high_sump_does_not_end_the_drain() {
    let mut draining = Operation::start(plan(60, 0, 60), None);
    assert_eq!(
        draining.advance(
            SECOND,
            SECOND,
            Some(LevelConditions {
                sump_high: true,
                ..HEALTHY
            })
        ),
        Step::Continue
    );
}

#[test]
fn full_drain_plan_starts_in_emptying() {
    let operation = Operation::start(OperationPlan::full_drain(), None);

    assert_eq!(operation.plan.kind, OperationKind::FullDrain);
    assert_eq!(operation.phase, Phase::Emptying);
    assert_eq!(operation.remaining_s(), 0);
}

#[test]
fn full_fill_plan_starts_in_batch_pumping() {
    let operation = Operation::start(OperationPlan::full_fill(), None);

    assert_eq!(operation.plan.kind, OperationKind::FullFill);
    assert_eq!(operation.phase, Phase::BatchPumping);
    assert_eq!(operation.remaining_s(), 0);
    assert_eq!(Phase::BarrelFilling.index(), 5);
}

fn empty_for(
    operation: &mut Operation,
    seconds: u64,
    levels: Option<LevelConditions>,
    floats: FloatConditions,
) -> Step {
    let mut last = Step::Continue;
    for _ in 0..seconds {
        last = operation.advance_floats(SECOND, SECOND, levels, floats);
        if last != Step::Continue {
            return last;
        }
    }
    last
}

const DRY_SUMP: LevelConditions = LevelConditions {
    sump_low: true,
    ..HEALTHY
};

#[test]
fn a_full_drain_estimate_needs_volume_and_drain_flow() {
    assert_eq!(full_drain_estimate_s(Some(100), Some(3600)), Some(100));
    assert_eq!(full_drain_estimate_s(Some(250), Some(600)), Some(1500));
    assert_eq!(full_drain_estimate_s(None, Some(3600)), None);
    assert_eq!(full_drain_estimate_s(Some(100), None), None);
    assert_eq!(full_drain_estimate_s(Some(100), Some(0)), None);
    assert_eq!(full_drain_timeout_s(100), 150);
    assert_eq!(full_drain_timeout_s(101), 152);
    assert_eq!(full_drain_timeout_s(u32::MAX), u32::MAX);
}

const HIGH_SUMP: LevelConditions = LevelConditions {
    sump_high: true,
    ..HEALTHY
};

fn paused_drain() -> Operation {
    let mut operation = Operation::start(OperationPlan::full_drain_for(1000), None);
    assert_eq!(
        empty_for(
            &mut operation,
            30,
            Some(DRY_SUMP),
            FloatConditions::default()
        ),
        Step::PhaseChanged
    );
    operation
}

#[test]
fn emptying_pauses_the_pump_once_the_dry_sump_held_for_thirty_seconds() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(1000), None);
    let floats = FloatConditions::default();

    assert_eq!(
        empty_for(&mut operation, 10, Some(HEALTHY), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 29, Some(DRY_SUMP), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 1, Some(HEALTHY), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 29, Some(DRY_SUMP), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 1, Some(DRY_SUMP), floats),
        Step::PhaseChanged
    );
    assert_eq!(operation.phase, Phase::Settling);
}

#[test]
fn a_sump_left_dry_for_fifteen_minutes_ends_emptied() {
    let mut operation = paused_drain();
    let floats = FloatConditions::default();

    assert_eq!(
        empty_for(&mut operation, 899, Some(DRY_SUMP), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 1, Some(DRY_SUMP), floats),
        Step::Finished(OperationResult::Emptied)
    );
    assert_eq!(operation.record(OperationResult::Emptied).drain_ran_s, 30);
}

#[test]
fn a_sump_filled_by_the_hose_for_two_minutes_is_drained_again() {
    let mut operation = paused_drain();
    let floats = FloatConditions::default();

    assert_eq!(
        empty_for(&mut operation, 800, Some(DRY_SUMP), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 119, Some(HEALTHY), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 1, Some(HEALTHY), floats),
        Step::PhaseChanged
    );
    assert_eq!(operation.phase, Phase::Emptying);
    assert_eq!(
        empty_for(&mut operation, 30, Some(DRY_SUMP), floats),
        Step::PhaseChanged
    );
    assert_eq!(
        empty_for(&mut operation, 899, Some(DRY_SUMP), floats),
        Step::Continue
    );
}

#[test]
fn a_high_sump_ends_the_pause_at_once() {
    let mut operation = paused_drain();

    assert_eq!(
        empty_for(
            &mut operation,
            1,
            Some(HIGH_SUMP),
            FloatConditions::default()
        ),
        Step::PhaseChanged
    );
    assert_eq!(operation.phase, Phase::Emptying);
}

#[test]
fn a_sump_that_keeps_flickering_ends_drain_timeout_after_four_hours_of_pauses() {
    let mut operation = paused_drain();
    let floats = FloatConditions::default();

    let mut last = Step::Continue;
    for _ in 0..(4 * 3600 / 120) {
        assert_eq!(last, Step::Continue);
        empty_for(&mut operation, 60, Some(HEALTHY), floats);
        last = empty_for(&mut operation, 60, Some(DRY_SUMP), floats);
    }
    assert_eq!(last, Step::Continue);
    assert_eq!(
        empty_for(&mut operation, 1, Some(HEALTHY), floats),
        Step::Finished(OperationResult::DrainTimeout)
    );
}

#[test]
fn a_pause_without_levels_aborts_instead_of_claiming_empty() {
    let mut operation = paused_drain();
    let floats = FloatConditions::default();

    assert_eq!(empty_for(&mut operation, 29, None, floats), Step::Continue);
    assert_eq!(
        empty_for(&mut operation, 1, None, floats),
        Step::Finished(OperationResult::Aborted)
    );
}

#[test]
fn a_tripped_sump_minimum_float_counts_as_dry() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(1000), None);
    let tripped = FloatConditions {
        sump_min: true,
        ..FloatConditions::default()
    };

    assert_eq!(
        empty_for(&mut operation, 30, Some(HEALTHY), tripped),
        Step::PhaseChanged
    );
    assert_eq!(
        empty_for(&mut operation, 900, None, tripped),
        Step::Finished(OperationResult::Emptied)
    );
}

#[test]
fn emptying_times_out_after_one_and_a_half_estimates() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(100), None);
    let floats = FloatConditions::default();

    assert_eq!(
        empty_for(&mut operation, 150, Some(HEALTHY), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 1, Some(HEALTHY), floats),
        Step::Finished(OperationResult::DrainTimeout)
    );
}

#[test]
fn emptying_aborts_after_thirty_seconds_without_levels() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(1000), None);
    let floats = FloatConditions::default();

    assert_eq!(empty_for(&mut operation, 29, None, floats), Step::Continue);
    assert_eq!(
        empty_for(&mut operation, 1, None, floats),
        Step::Finished(OperationResult::Aborted)
    );
}

#[test]
fn a_resumed_emptying_restarts_the_sump_minimum_debounce() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(1000), None);
    let floats = FloatConditions::default();
    assert_eq!(
        empty_for(&mut operation, 20, Some(DRY_SUMP), floats),
        Step::Continue
    );

    let stored = serde_json::to_string(&operation).expect("encode");
    let mut restored: Operation = serde_json::from_str(&stored).expect("decode");
    restored.resume();

    assert_eq!(
        empty_for(&mut restored, 29, Some(DRY_SUMP), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut restored, 1, Some(DRY_SUMP), floats),
        Step::PhaseChanged
    );
}

#[test]
fn a_full_drain_never_counts_as_a_water_change_drain() {
    let mut last = LastOperations::default();
    let mut operation = Operation::start(OperationPlan::full_drain_for(100), Some(500));
    operation.ran_ms[Phase::Emptying.index()] = 60 * SECOND;
    let record = operation.record(OperationResult::Emptied);

    last.remember(&operation, record);

    assert_eq!(last.full_drain, Some(record));
    assert_eq!(last.water_change, None);
    assert_eq!(last.drained_at, None);
    assert_eq!(last.last_drain_started_at(), None);
}

#[test]
fn missing_levels_do_not_count_towards_the_emptied_debounce() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(1000), None);
    let floats = FloatConditions::default();

    assert_eq!(empty_for(&mut operation, 29, None, floats), Step::Continue);
    assert_eq!(
        empty_for(&mut operation, 29, Some(DRY_SUMP), floats),
        Step::Continue
    );
    assert_eq!(
        empty_for(&mut operation, 1, Some(DRY_SUMP), floats),
        Step::PhaseChanged
    );
}

#[test]
fn a_dry_sump_does_not_count_towards_the_missing_levels_abort() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(1000), None);
    let floats = FloatConditions::default();

    assert_eq!(
        empty_for(&mut operation, 29, Some(DRY_SUMP), floats),
        Step::Continue
    );
    assert_eq!(empty_for(&mut operation, 29, None, floats), Step::Continue);
    assert_eq!(
        empty_for(&mut operation, 1, None, floats),
        Step::Finished(OperationResult::Aborted)
    );
}

#[test]
fn a_tripped_sump_maximum_float_ends_the_drain_pause() {
    let mut operation = Operation::start(OperationPlan::full_drain_for(600), None);
    operation.phase = Phase::Settling;
    let floats = FloatConditions {
        sump_max: true,
        ..FloatConditions::default()
    };

    assert_eq!(
        operation.advance_floats(SECOND, SECOND, Some(HEALTHY), floats),
        Step::PhaseChanged
    );
    assert_eq!(operation.phase, Phase::Emptying);
}
