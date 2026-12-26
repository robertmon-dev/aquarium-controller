use std::borrow::Cow;
use std::time::{Duration, UNIX_EPOCH};

use sqlx::migrate::Migrator;
use sqlx::postgres::PgPoolOptions;

use crate::adapters::outbound::postgres::{isolated, PostgresPreferences};
use crate::domain::{
    Alert, Boot, IncidentKey, IncidentKind, LastReading, Notice, Occurrence, Subject,
};
use crate::ports::History;

const T: i64 = 1_700_000_000;

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn the_history_becomes_incidents() -> anyhow::Result<()> {
    let options = isolated("incidents_migration").await?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let all = sqlx::migrate!();
    let before = Migrator {
        migrations: Cow::Owned(
            all.migrations
                .iter()
                .filter(|migration| migration.version < 8)
                .cloned()
                .collect(),
        ),
        ..sqlx::migrate!()
    };
    before.run(&pool).await?;
    for (offset, kind, subject, celsius, status) in [
        (0, "telemetry_missing", None, None, "read"),
        (180, "telemetry_restored", None, None, "read"),
        (1000, "temperature_high", None, Some(29.4_f32), "unread"),
        (2800, "temperature_normal", None, None, "unread"),
        (3000, "circulation_starved", None, None, "unread"),
        (5000, "circulation_starved", None, None, "unread"),
        (6000, "debug_entered", None, None, "unread"),
        (7000, "leak_cleared", None, None, "unread"),
        (8000, "heater_sensor_fault", Some("tank"), None, "unread"),
        (8300, "heater_recovered", Some("tank"), None, "unread"),
        (13200, "debug_reminder", Some("120"), None, "unread"),
    ] {
        sqlx::query(
            "INSERT INTO notifications (created_at, kind, subject, celsius, status, queued_at)
             VALUES (to_timestamp($1), $2, $3, $4, $5::notification_status, now())",
        )
        .bind(T + offset)
        .bind(kind)
        .bind(subject)
        .bind(celsius)
        .bind(status)
        .execute(&pool)
        .await?;
    }
    all.run(&pool).await?;

    type Row = (String, i64, Option<i64>, bool, Option<f32>, String);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT kind, extract(epoch FROM started_at)::bigint, extract(epoch FROM ended_at)::bigint,
         end_known, peak_celsius, status::text FROM incidents ORDER BY started_at",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(
        rows,
        [
            (
                "telemetry_missing".into(),
                T,
                Some(T + 180),
                true,
                None,
                "read".into()
            ),
            (
                "temperature_high".into(),
                T + 1000,
                Some(T + 2800),
                true,
                Some(29.4),
                "unread".into()
            ),
            (
                "circulation_starved".into(),
                T + 3000,
                Some(T + 3000),
                false,
                None,
                "unread".into()
            ),
            (
                "circulation_starved".into(),
                T + 5000,
                None,
                true,
                None,
                "unread".into()
            ),
            ("debug".into(), T + 6000, None, true, None, "unread".into()),
            (
                "heater_sensor_fault".into(),
                T + 8000,
                Some(T + 8300),
                true,
                None,
                "unread".into()
            ),
        ]
    );
    let unlinked: Vec<(String,)> =
        sqlx::query_as("SELECT kind FROM notifications WHERE incident_id IS NULL")
            .fetch_all(&pool)
            .await?;
    assert_eq!(unlinked, [("leak_cleared".to_string(),)]);
    let status_left: (i64,) = sqlx::query_as(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema = 'incidents_migration' AND table_name = 'notifications'
           AND column_name = 'status'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(status_left.0, 0);
    Ok(())
}
fn at(offset: i64) -> std::time::SystemTime {
    UNIX_EPOCH + Duration::from_secs((T + offset) as u64)
}

fn raised(notice: Notice, subject: Option<&str>, celsius: Option<f32>) -> Occurrence {
    Alert {
        notice,
        celsius,
        subject: subject.and_then(Subject::new),
        debug: false,
    }
    .into()
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn occurrences_open_close_and_attach_incidents() -> anyhow::Result<()> {
    let history = PostgresPreferences::connect(isolated("incidents_record").await?).await?;
    let lost = Occurrence::Raised {
        alert: Notice::TelemetryMissing.into(),
        last: Some(LastReading {
            at: at(-60),
            celsius: Some(24.8),
        }),
    };
    history.record(lost, at(0)).await?;
    history
        .record(raised(Notice::TemperatureHigh, None, Some(30.5)), at(10))
        .await?;
    history
        .record(
            Occurrence::Peak(IncidentKey::plain(IncidentKind::TemperatureHigh), 31.2),
            at(20),
        )
        .await?;
    history
        .record(
            Occurrence::Peak(IncidentKey::plain(IncidentKind::TemperatureHigh), 30.9),
            at(25),
        )
        .await?;
    history
        .record(raised(Notice::FloatTripped, Some("sump_max"), None), at(30))
        .await?;
    history
        .record(raised(Notice::FloatTripped, Some("sump_max"), None), at(35))
        .await?;
    history
        .record(
            Occurrence::Ended(IncidentKey {
                kind: IncidentKind::FloatTripped,
                subject: Subject::new("sump_max"),
            }),
            at(40),
        )
        .await?;
    history
        .record(
            raised(Notice::HeaterSensorFault, Some("tank"), None),
            at(50),
        )
        .await?;
    history
        .record(raised(Notice::HeaterRecovered, Some("tank"), None), at(60))
        .await?;
    history
        .record(raised(Notice::TelemetryRestored, None, None), at(70))
        .await?;
    history
        .record(raised(Notice::DebugEntered, None, None), at(80))
        .await?;
    history
        .record(raised(Notice::DebugReminder, Some("120"), None), at(90))
        .await?;

    let mut open = history.open_incidents().await?;
    open.sort_by_key(|incident| format!("{:?}", incident.key.kind));
    let kinds: Vec<IncidentKind> = open.iter().map(|incident| incident.key.kind).collect();
    assert_eq!(
        kinds,
        [
            IncidentKind::Debug,
            IncidentKind::HeaterSensorFault,
            IncidentKind::TemperatureHigh
        ]
    );
    assert_eq!(open[1].key.subject, Subject::new("tank"));
    assert_eq!(open[2].peak, Some(31.2));

    let pool = &history.0;
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT i.kind, count(n.id) FROM incidents i LEFT JOIN notifications n ON n.incident_id = i.id
         GROUP BY i.kind ORDER BY i.kind",
    )
    .fetch_all(pool)
    .await?;
    assert_eq!(
        counts,
        [
            ("debug".into(), 2),
            ("float_tripped".into(), 2),
            ("heater_sensor_fault".into(), 1),
            ("telemetry_missing".into(), 2),
            ("temperature_high".into(), 1),
        ]
    );
    let lost: (Option<i64>, Option<f32>, Option<i64>) = sqlx::query_as(
        "SELECT extract(epoch FROM last_reading_at)::bigint, last_celsius,
         extract(epoch FROM ended_at)::bigint FROM incidents WHERE kind = 'telemetry_missing'",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(lost, (Some(T - 60), Some(24.8), Some(T + 70)));

    let persisted: (String, String) =
        sqlx::query_as("SELECT severity, run_mode FROM incidents WHERE kind = 'float_tripped'")
            .fetch_one(pool)
            .await?;
    assert_eq!(persisted, ("critical".into(), "normal".into()));

    history
        .record(
            Occurrence::Ended(IncidentKey {
                kind: IncidentKind::FloatTripped,
                subject: Subject::new("sump_max"),
            }),
            at(100),
        )
        .await?;
    history
        .record(
            Occurrence::Peak(IncidentKey::plain(IncidentKind::TemperatureLow), 22.0),
            at(101),
        )
        .await?;
    history
        .record(raised(Notice::TelemetryRestored, None, None), at(102))
        .await?;
    history
        .record(raised(Notice::DebugLeft, None, None), at(103))
        .await?;
    history
        .record(raised(Notice::DebugReminder, Some("240"), None), at(104))
        .await?;
    let reminder: (Option<i64>,) = sqlx::query_as(
        "SELECT incident_id FROM notifications WHERE kind = 'debug_reminder' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(reminder.0, None);
    let float_ended: (Option<i64>,) = sqlx::query_as(
        "SELECT extract(epoch FROM ended_at)::bigint FROM incidents WHERE kind = 'float_tripped'",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(float_ended.0, Some(T + 40));

    history
        .record(raised(Notice::TemperatureLow, None, Some(23.5)), at(110))
        .await?;
    for (offset, celsius) in [(111, 23.0), (112, 22.5), (113, 22.8)] {
        history
            .record(
                Occurrence::Peak(IncidentKey::plain(IncidentKind::TemperatureLow), celsius),
                at(offset),
            )
            .await?;
    }
    let low = history
        .open_incidents()
        .await?
        .into_iter()
        .find(|incident| incident.key.kind == IncidentKind::TemperatureLow)
        .map(|incident| incident.peak);
    assert_eq!(low, Some(Some(22.5)));

    history
        .record(raised(Notice::TemperatureNormal, None, None), at(120))
        .await?;
    let mut remaining: Vec<IncidentKind> = history
        .open_incidents()
        .await?
        .into_iter()
        .map(|incident| incident.key.kind)
        .collect();
    remaining.sort_by_key(|kind| kind.as_str());
    assert_eq!(remaining, [IncidentKind::HeaterSensorFault]);

    let debugging = Occurrence::Raised {
        alert: Alert {
            notice: Notice::PhLatched,
            celsius: None,
            subject: None,
            debug: true,
        },
        last: None,
    };
    history.record(debugging, at(130)).await?;
    let ph: (String, String) =
        sqlx::query_as("SELECT severity, run_mode FROM incidents WHERE kind = 'ph_latched'")
            .fetch_one(pool)
            .await?;
    assert_eq!(ph, ("warning".into(), "debug".into()));
    Ok(())
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn a_dry_probe_closes_only_its_own_leak() -> anyhow::Result<()> {
    let history = PostgresPreferences::connect(isolated("incidents_leaks").await?).await?;
    for (offset, subject) in [
        (0, Some("under_reservoir")),
        (10, Some("under_sump")),
        (20, None),
    ] {
        history
            .record(raised(Notice::LeakDetected, subject, None), at(offset))
            .await?;
    }
    history
        .record(
            raised(Notice::LeakCleared, Some("under_reservoir"), None),
            at(30),
        )
        .await?;
    let mut open: Vec<Option<Subject>> = history
        .open_incidents()
        .await?
        .into_iter()
        .map(|incident| incident.key.subject)
        .collect();
    open.sort_by_key(|subject| subject.map(|subject| subject.as_str().to_owned()));
    assert_eq!(open, [None, Subject::new("under_sump")]);
    let linked: (Option<String>,) = sqlx::query_as(
        "SELECT i.subject FROM notifications n JOIN incidents i ON i.id = n.incident_id
         WHERE n.kind = 'leak_cleared'",
    )
    .fetch_one(&history.0)
    .await?;
    assert_eq!(linked.0.as_deref(), Some("under_reservoir"));
    Ok(())
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn recorded_occurrences_wait_in_the_outbox_in_order() -> anyhow::Result<()> {
    let history = PostgresPreferences::connect(isolated("incidents_outbox").await?).await?;
    history
        .record(raised(Notice::LeakDetected, None, None), at(0))
        .await?;
    history
        .record(
            raised(Notice::TemperatureHigh, Some("tank"), Some(30.5)),
            at(10),
        )
        .await?;
    let cleared = Alert {
        debug: true,
        ..Alert::from(Notice::LeakCleared)
    };
    history.record(cleared.into(), at(20)).await?;

    let first = history.waiting().await?.expect("first waiting");
    assert_eq!(first.alert.notice, Notice::LeakDetected);
    assert_eq!(first.raised, at(0));
    history.queued(first.id).await?;

    let second = history.waiting().await?.expect("second waiting");
    assert!(second.id > first.id);
    assert_eq!(second.alert.notice, Notice::TemperatureHigh);
    assert_eq!(second.alert.celsius, Some(30.5));
    assert_eq!(second.alert.subject, Subject::new("tank"));
    history.queued(second.id).await?;

    let third = history.waiting().await?.expect("third waiting");
    assert!(third.id > second.id);
    assert_eq!(third.alert.notice, Notice::LeakCleared);
    assert!(third.alert.debug);
    history.queued(third.id).await?;

    assert!(history.waiting().await?.is_none());
    Ok(())
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database at IRON_VOX_TEST_DATABASE_URL"]
async fn a_boot_raises_one_closed_incident_however_often_it_is_recorded() -> anyhow::Result<()> {
    let history = PostgresPreferences::connect(isolated("device_boots").await?).await?;
    let boot = |id, unexpected, cause, debug| Boot {
        id,
        unexpected,
        cause: Subject::new(cause),
        debug,
    };
    let restart = boot(77, true, "task_watchdog:lighting", true);

    sqlx::query(
        "ALTER TABLE notifications ADD CONSTRAINT no_restarts CHECK (kind <> 'controller_restarted')",
    )
    .execute(&history.0)
    .await?;
    assert!(history
        .record(Occurrence::Booted(restart), at(0))
        .await
        .is_err());
    let (boots,): (i64,) = sqlx::query_as("SELECT count(*) FROM device_boots")
        .fetch_one(&history.0)
        .await?;
    let (incidents,): (i64,) = sqlx::query_as("SELECT count(*) FROM incidents")
        .fetch_one(&history.0)
        .await?;
    assert_eq!((boots, incidents), (0, 0));
    sqlx::query("ALTER TABLE notifications DROP CONSTRAINT no_restarts")
        .execute(&history.0)
        .await?;

    history.record(Occurrence::Booted(restart), at(0)).await?;
    history.record(Occurrence::Booted(restart), at(5)).await?;
    history
        .record(
            Occurrence::Booted(boot(78, false, "power_on", false)),
            at(10),
        )
        .await?;

    let (incidents, open): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE ended_at IS NULL) FROM incidents
         WHERE kind = 'controller_restarted'",
    )
    .fetch_one(&history.0)
    .await?;
    let (notifications,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM notifications WHERE kind = 'controller_restarted'")
            .fetch_one(&history.0)
            .await?;
    let (boots,): (i64,) = sqlx::query_as("SELECT count(*) FROM device_boots")
        .fetch_one(&history.0)
        .await?;
    assert_eq!((incidents, open, notifications, boots), (1, 0, 1, 2));

    let (incident_mode,): (String,) =
        sqlx::query_as("SELECT run_mode FROM incidents WHERE kind = 'controller_restarted'")
            .fetch_one(&history.0)
            .await?;
    let (notification_mode,): (String,) =
        sqlx::query_as("SELECT run_mode FROM notifications WHERE kind = 'controller_restarted'")
            .fetch_one(&history.0)
            .await?;
    assert_eq!(
        (incident_mode.as_str(), notification_mode.as_str()),
        ("debug", "debug")
    );

    let waiting = history.waiting().await?.expect("the restart alert");
    assert_eq!(waiting.alert.notice, Notice::ControllerRestarted);
    assert_eq!(
        waiting.alert.subject,
        Subject::new("task_watchdog:lighting")
    );
    assert!(waiting.alert.debug);
    Ok(())
}
