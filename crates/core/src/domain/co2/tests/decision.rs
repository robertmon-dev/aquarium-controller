use crate::domain::co2::{
    blocker, decide, validate_override, window, Co2Conditions, Co2Lockout, Co2OverrideState,
    Co2Reason, Co2Settings, Decision, LocalTime, PhLatch, MAX_OVERRIDE_S,
};

const SETTINGS: Co2Settings = Co2Settings::DEFAULT;
const JUNE: u8 = 6;
const NOON: LocalTime = LocalTime {
    minute: 12 * 60,
    month: JUNE,
};
const MIDNIGHT: LocalTime = LocalTime {
    minute: 0,
    month: JUNE,
};
const OPEN: Decision = Decision {
    open: true,
    reason: None,
};

const fn closed(reason: Co2Reason) -> Decision {
    Decision {
        open: false,
        reason: Some(reason),
    }
}

const fn clear() -> Co2Conditions {
    Co2Conditions {
        ph: Some(6.8),
        pumps_supervised: true,
        return_on: true,
        drain_on: false,
        makeup_on: false,
        operation_active: false,
        tank_overflow: false,
        circulation_starved: false,
        leak: false,
        flood_known: true,
        snapshot_fresh: true,
        system_drained: false,
    }
}

const UNLOCKED: Co2Lockout = Co2Lockout {
    manual_lock: false,
    ph_latch: None,
};

const LATCH: PhLatch = PhLatch {
    tripped_at_epoch_s: Some(1_796_380_000),
    ph: 6.31,
};

fn blocked_cases() -> [(Co2Lockout, Co2Conditions, Co2Reason); 14] {
    [
        (
            Co2Lockout {
                manual_lock: true,
                ph_latch: None,
            },
            clear(),
            Co2Reason::ManualLock,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                system_drained: true,
                ..clear()
            },
            Co2Reason::SystemDrained,
        ),
        (
            Co2Lockout {
                manual_lock: false,
                ph_latch: Some(LATCH),
            },
            clear(),
            Co2Reason::PhLow,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                leak: true,
                ..clear()
            },
            Co2Reason::Leak,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                snapshot_fresh: false,
                ..clear()
            },
            Co2Reason::SnapshotStale,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                flood_known: false,
                ..clear()
            },
            Co2Reason::FloodUnavailable,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                ph: None,
                ..clear()
            },
            Co2Reason::PhUnavailable,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                pumps_supervised: false,
                ..clear()
            },
            Co2Reason::PumpsUnsupervised,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                return_on: false,
                ..clear()
            },
            Co2Reason::ReturnOff,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                tank_overflow: true,
                ..clear()
            },
            Co2Reason::TankOverflow,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                circulation_starved: true,
                ..clear()
            },
            Co2Reason::CirculationStarved,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                operation_active: true,
                ..clear()
            },
            Co2Reason::WaterMoving,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                drain_on: true,
                ..clear()
            },
            Co2Reason::WaterMoving,
        ),
        (
            UNLOCKED,
            Co2Conditions {
                makeup_on: true,
                ..clear()
            },
            Co2Reason::WaterMoving,
        ),
    ]
}

fn auto(time: Option<LocalTime>) -> Decision {
    decide(time, &SETTINGS, &UNLOCKED, &clear(), None)
}

fn forced(time: Option<LocalTime>, state: Co2OverrideState) -> Decision {
    decide(time, &SETTINGS, &UNLOCKED, &clear(), Some(state))
}

#[test]
fn rules_one_to_eleven_close_the_valve_with_their_reason() {
    for (lockout, conditions, reason) in blocked_cases() {
        assert_eq!(blocker(&lockout, &conditions), Some(reason));
        assert_eq!(
            decide(Some(NOON), &SETTINGS, &lockout, &conditions, None),
            closed(reason),
            "{reason:?}"
        );
    }
}

#[test]
fn rule_twelve_an_off_override_closes_the_valve() {
    assert_eq!(
        forced(Some(NOON), Co2OverrideState::Off),
        closed(Co2Reason::ManualOff)
    );
}

#[test]
fn rule_thirteen_an_on_override_opens_the_valve_outside_the_window() {
    assert_eq!(forced(Some(MIDNIGHT), Co2OverrideState::On), OPEN);
}

#[test]
fn rule_fourteen_without_local_time_the_valve_stays_closed() {
    assert_eq!(auto(None), closed(Co2Reason::TimeUnavailable));
}

#[test]
fn rule_fourteen_a_month_outside_the_calendar_counts_as_missing_time() {
    for month in [0, 13, u8::MAX] {
        let time = Some(LocalTime {
            minute: NOON.minute,
            month,
        });

        assert_eq!(
            auto(time),
            closed(Co2Reason::TimeUnavailable),
            "month {month}"
        );
        assert_eq!(forced(time, Co2OverrideState::On), OPEN, "month {month}");
        assert_eq!(
            forced(time, Co2OverrideState::Off),
            closed(Co2Reason::ManualOff),
            "month {month}"
        );
    }
}

#[test]
fn a_minute_past_the_end_of_the_day_is_outside_the_window() {
    for minute in [1440, 1441, u16::MAX] {
        for month in 1..=12 {
            assert_eq!(
                auto(Some(LocalTime { minute, month })),
                closed(Co2Reason::OutsideWindow),
                "minute {minute} month {month}"
            );
        }
    }
}

#[test]
fn rule_fifteen_the_valve_opens_inside_the_window() {
    assert_eq!(auto(Some(NOON)), OPEN);
}

#[test]
fn rule_sixteen_the_valve_closes_outside_the_window() {
    assert_eq!(auto(Some(MIDNIGHT)), closed(Co2Reason::OutsideWindow));
}

#[test]
fn the_window_edges_are_half_open() {
    let edges = window(JUNE, &SETTINGS);
    let at = |minute| {
        auto(Some(LocalTime {
            minute,
            month: JUNE,
        }))
    };

    assert_eq!(at(edges.opens_at_min - 1), closed(Co2Reason::OutsideWindow));
    assert_eq!(at(edges.opens_at_min), OPEN);
    assert_eq!(at(edges.closes_at_min - 1), OPEN);
    assert_eq!(at(edges.closes_at_min), closed(Co2Reason::OutsideWindow));
}

#[test]
fn the_window_follows_the_month() {
    let december = window(12, &SETTINGS);
    let june = window(JUNE, &SETTINGS);
    let early = LocalTime {
        minute: june.opens_at_min,
        month: 12,
    };

    assert!(june.opens_at_min < december.opens_at_min);
    assert_eq!(auto(Some(early)), closed(Co2Reason::OutsideWindow));
}

#[test]
fn clear_conditions_have_no_blocker() {
    assert_eq!(blocker(&UNLOCKED, &clear()), None);
}

#[test]
fn a_default_lockout_blocks_nothing() {
    assert_eq!(blocker(&Co2Lockout::default(), &clear()), None);
    assert_eq!(
        decide(
            Some(NOON),
            &SETTINGS,
            &Co2Lockout::default(),
            &clear(),
            None
        ),
        OPEN
    );
}

#[test]
fn the_safe_lockout_blocks_with_a_manual_lock() {
    assert_eq!(
        decide(
            Some(NOON),
            &SETTINGS,
            &Co2Lockout::SAFE,
            &clear(),
            Some(Co2OverrideState::On)
        ),
        closed(Co2Reason::ManualLock)
    );
}

#[test]
fn stale_conditions_block_as_a_stale_snapshot() {
    assert_eq!(
        blocker(
            &UNLOCKED,
            &Co2Conditions {
                system_drained: false,
                ..Co2Conditions::STALE
            }
        ),
        Some(Co2Reason::SnapshotStale)
    );
}

#[test]
fn unknown_conditions_count_as_drained() {
    assert_eq!(
        blocker(&UNLOCKED, &Co2Conditions::STALE),
        Some(Co2Reason::SystemDrained)
    );
}

#[test]
fn blockers_win_in_the_spec_order() {
    let mut lockout = Co2Lockout {
        manual_lock: true,
        ph_latch: Some(LATCH),
    };
    let mut conditions = Co2Conditions {
        ph: None,
        pumps_supervised: false,
        return_on: false,
        drain_on: true,
        makeup_on: true,
        operation_active: true,
        tank_overflow: true,
        circulation_starved: true,
        leak: true,
        flood_known: false,
        snapshot_fresh: false,
        system_drained: true,
    };

    for expected in [
        Co2Reason::ManualLock,
        Co2Reason::SystemDrained,
        Co2Reason::PhLow,
        Co2Reason::Leak,
        Co2Reason::SnapshotStale,
        Co2Reason::FloodUnavailable,
        Co2Reason::PhUnavailable,
        Co2Reason::PumpsUnsupervised,
        Co2Reason::ReturnOff,
        Co2Reason::TankOverflow,
        Co2Reason::CirculationStarved,
        Co2Reason::WaterMoving,
    ] {
        assert_eq!(blocker(&lockout, &conditions), Some(expected));

        match expected {
            Co2Reason::ManualLock => lockout.manual_lock = false,
            Co2Reason::SystemDrained => conditions.system_drained = false,
            Co2Reason::PhLow => lockout.ph_latch = None,
            Co2Reason::Leak => conditions.leak = false,
            Co2Reason::SnapshotStale => conditions.snapshot_fresh = true,
            Co2Reason::FloodUnavailable => conditions.flood_known = true,
            Co2Reason::PhUnavailable => conditions.ph = Some(6.8),
            Co2Reason::PumpsUnsupervised => conditions.pumps_supervised = true,
            Co2Reason::ReturnOff => conditions.return_on = true,
            Co2Reason::TankOverflow => conditions.tank_overflow = false,
            Co2Reason::CirculationStarved => conditions.circulation_starved = false,
            _ => {
                conditions.operation_active = false;
                conditions.drain_on = false;
                conditions.makeup_on = false;
            }
        }
    }

    assert_eq!(blocker(&lockout, &conditions), None);
}

#[test]
fn a_manual_lock_wins_over_a_leak() {
    let lockout = Co2Lockout {
        manual_lock: true,
        ph_latch: Some(LATCH),
    };
    let conditions = Co2Conditions {
        leak: true,
        ..clear()
    };

    assert_eq!(
        decide(Some(NOON), &SETTINGS, &lockout, &conditions, None),
        closed(Co2Reason::ManualLock)
    );
}

#[test]
fn a_stale_snapshot_wins_over_missing_flood_probes() {
    let conditions = Co2Conditions {
        snapshot_fresh: false,
        flood_known: false,
        ..clear()
    };

    assert_eq!(
        blocker(&UNLOCKED, &conditions),
        Some(Co2Reason::SnapshotStale)
    );
}

#[test]
fn missing_flood_probes_win_over_a_missing_ph() {
    let conditions = Co2Conditions {
        flood_known: false,
        ph: None,
        ..clear()
    };

    assert_eq!(
        blocker(&UNLOCKED, &conditions),
        Some(Co2Reason::FloodUnavailable)
    );
}

#[test]
fn a_leak_wins_over_missing_flood_probes() {
    let conditions = Co2Conditions {
        leak: true,
        flood_known: false,
        ..clear()
    };

    assert_eq!(blocker(&UNLOCKED, &conditions), Some(Co2Reason::Leak));
}

#[test]
fn every_blocker_wins_over_an_on_override() {
    for (lockout, conditions, reason) in blocked_cases() {
        assert_eq!(
            decide(
                Some(NOON),
                &SETTINGS,
                &lockout,
                &conditions,
                Some(Co2OverrideState::On)
            ),
            closed(reason),
            "{reason:?}"
        );
    }
}

#[test]
fn every_blocker_wins_over_missing_time() {
    for (lockout, conditions, reason) in blocked_cases() {
        assert_eq!(
            decide(None, &SETTINGS, &lockout, &conditions, None),
            closed(reason),
            "{reason:?}"
        );
    }
}

#[test]
fn stale_conditions_close_even_an_on_override() {
    assert_eq!(
        decide(
            Some(NOON),
            &SETTINGS,
            &UNLOCKED,
            &Co2Conditions {
                system_drained: false,
                ..Co2Conditions::STALE
            },
            Some(Co2OverrideState::On)
        ),
        closed(Co2Reason::SnapshotStale)
    );
}

#[test]
fn an_off_override_wins_over_the_window() {
    assert_eq!(auto(Some(NOON)), OPEN);
    assert_eq!(
        forced(Some(NOON), Co2OverrideState::Off),
        closed(Co2Reason::ManualOff)
    );
}

#[test]
fn an_on_override_opens_without_local_time() {
    assert_eq!(forced(None, Co2OverrideState::On), OPEN);
}

#[test]
fn an_off_override_wins_over_missing_time() {
    assert_eq!(
        forced(None, Co2OverrideState::Off),
        closed(Co2Reason::ManualOff)
    );
}

#[test]
fn an_override_lasts_between_one_second_and_four_hours() {
    assert_eq!(validate_override(1), Ok(()));
    assert_eq!(validate_override(MAX_OVERRIDE_S), Ok(()));
    assert!(validate_override(0).is_err());
    assert!(validate_override(MAX_OVERRIDE_S + 1).is_err());
}

#[test]
fn co2_closed_with_reason_system_drained() {
    let conditions = Co2Conditions {
        system_drained: true,
        ..clear()
    };

    assert_eq!(
        decide(Some(NOON), &SETTINGS, &UNLOCKED, &conditions, None),
        closed(Co2Reason::SystemDrained)
    );
    assert_eq!(
        decide(
            Some(NOON),
            &SETTINGS,
            &UNLOCKED,
            &conditions,
            Some(Co2OverrideState::On)
        ),
        closed(Co2Reason::SystemDrained)
    );
}

#[test]
fn co2_does_not_reopen_by_itself_when_window_open_and_ph_unavailable() {
    let drained = Co2Conditions {
        ph: None,
        system_drained: true,
        ..clear()
    };
    let cleared = Co2Conditions {
        system_drained: false,
        ..drained
    };

    assert_eq!(
        decide(Some(NOON), &SETTINGS, &UNLOCKED, &drained, None),
        closed(Co2Reason::SystemDrained)
    );
    assert_eq!(
        decide(Some(NOON), &SETTINGS, &UNLOCKED, &cleared, None),
        closed(Co2Reason::PhUnavailable)
    );
    assert_eq!(
        decide(
            Some(NOON),
            &SETTINGS,
            &UNLOCKED,
            &Co2Conditions {
                ph: Some(6.8),
                ..cleared
            },
            None
        ),
        OPEN
    );
    assert_eq!(
        decide(
            Some(MIDNIGHT),
            &SETTINGS,
            &UNLOCKED,
            &Co2Conditions {
                ph: Some(6.8),
                ..cleared
            },
            None
        ),
        closed(Co2Reason::OutsideWindow)
    );
}
