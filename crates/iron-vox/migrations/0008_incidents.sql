CREATE TABLE incidents (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind text NOT NULL,
    subject text,
    severity text NOT NULL CHECK (severity IN ('critical', 'warning', 'info')),
    run_mode text NOT NULL DEFAULT 'normal' CHECK (run_mode IN ('normal', 'debug')),
    started_at timestamptz NOT NULL,
    ended_at timestamptz,
    end_known boolean NOT NULL DEFAULT true,
    peak_celsius real,
    last_reading_at timestamptz,
    last_celsius real,
    status notification_status NOT NULL DEFAULT 'unread',
    status_changed_at timestamptz
);

CREATE UNIQUE INDEX incidents_open ON incidents (kind, subject) NULLS NOT DISTINCT
    WHERE ended_at IS NULL;

CREATE INDEX incidents_by_status ON incidents (status, started_at DESC);

CREATE INDEX incidents_history ON incidents (ended_at DESC, id DESC) WHERE status <> 'archived';

ALTER TABLE notifications ADD COLUMN incident_id bigint REFERENCES incidents (id);

CREATE TEMPORARY TABLE incident_openers (
    notice text PRIMARY KEY,
    kind text NOT NULL,
    severity text NOT NULL
) ON COMMIT DROP;

INSERT INTO incident_openers VALUES
    ('telemetry_missing', 'telemetry_missing', 'warning'),
    ('leak_detected', 'leak', 'critical'),
    ('temperature_high', 'temperature_high', 'warning'),
    ('temperature_low', 'temperature_low', 'warning'),
    ('ph_latched', 'ph_latched', 'warning'),
    ('heater_probe_divergence', 'heater_probe_divergence', 'critical'),
    ('heater_sensor_fault', 'heater_sensor_fault', 'warning'),
    ('heater_over_temperature', 'heater_over_temperature', 'critical'),
    ('heater_output_fault', 'heater_output_fault', 'critical'),
    ('circulation_starved', 'circulation_starved', 'critical'),
    ('return_held', 'return_held', 'warning'),
    ('level_sensors_suspect', 'level_sensors_suspect', 'warning'),
    ('expander_unavailable', 'expander_unavailable', 'warning'),
    ('float_tripped', 'float_tripped', 'critical'),
    ('floats_power_suspect', 'floats_power_suspect', 'critical'),
    ('floats_unavailable', 'floats_unavailable', 'warning'),
    ('float_sensor_mismatch', 'float_sensor_mismatch', 'warning'),
    ('barrel_fault', 'barrel_fault', 'warning'),
    ('co2_valve_fault', 'co2_valve_fault', 'critical'),
    ('storage_fault', 'storage_fault', 'warning'),
    ('debug_entered', 'debug', 'info');

CREATE TEMPORARY TABLE incident_closers (
    notice text NOT NULL,
    kind text NOT NULL
) ON COMMIT DROP;

INSERT INTO incident_closers VALUES
    ('telemetry_restored', 'telemetry_missing'),
    ('leak_cleared', 'leak'),
    ('temperature_normal', 'temperature_high'),
    ('temperature_normal', 'temperature_low'),
    ('heater_recovered', 'heater_probe_divergence'),
    ('heater_recovered', 'heater_sensor_fault'),
    ('heater_recovered', 'heater_over_temperature'),
    ('heater_recovered', 'heater_output_fault'),
    ('debug_left', 'debug');

CREATE TEMPORARY TABLE opened ON COMMIT DROP AS
SELECT n.id AS notification_id, o.kind, n.subject, o.severity, n.run_mode,
       n.created_at AS started_at, n.celsius, n.status, n.status_changed_at,
       lead(n.created_at) OVER (PARTITION BY o.kind, n.subject ORDER BY n.created_at, n.id)
           AS next_start,
       NULL::timestamptz AS closed_at
FROM notifications n
JOIN incident_openers o ON o.notice = n.kind;

UPDATE opened o SET closed_at = (
    SELECT min(c.created_at)
    FROM notifications c
    JOIN incident_closers k ON k.notice = c.kind AND k.kind = o.kind
    WHERE (c.created_at, c.id) > (o.started_at, o.notification_id)
      AND (o.next_start IS NULL OR c.created_at <= o.next_start)
      AND (c.subject IS NULL OR o.subject IS NULL OR c.subject = o.subject)
);

INSERT INTO incidents (kind, subject, severity, run_mode, started_at, ended_at, end_known,
                       peak_celsius, status, status_changed_at)
SELECT kind, subject, severity, run_mode, started_at,
       CASE
           WHEN closed_at IS NOT NULL THEN closed_at
           WHEN next_start IS NULL THEN NULL
           ELSE started_at
       END,
       closed_at IS NOT NULL OR next_start IS NULL,
       CASE WHEN kind IN ('temperature_high', 'temperature_low') THEN celsius END,
       status, status_changed_at
FROM opened
ORDER BY opened.started_at, opened.notification_id;

UPDATE notifications n SET incident_id = i.id
FROM opened o
JOIN incidents i ON i.kind = o.kind
    AND i.subject IS NOT DISTINCT FROM o.subject
    AND i.started_at = o.started_at
WHERE n.id = o.notification_id;

UPDATE notifications n SET incident_id = i.id
FROM incident_closers k
JOIN incidents i ON i.kind = k.kind
WHERE k.notice = n.kind
  AND i.end_known
  AND i.ended_at = n.created_at
  AND (n.subject IS NULL OR i.subject IS NULL OR n.subject = i.subject);

UPDATE notifications n SET incident_id = i.id
FROM incidents i
WHERE n.kind = 'debug_reminder'
  AND i.kind = 'debug'
  AND i.started_at <= n.created_at
  AND (i.ended_at IS NULL OR i.ended_at >= n.created_at);

DROP INDEX notifications_by_status;

ALTER TABLE notifications DROP COLUMN status, DROP COLUMN status_changed_at;
