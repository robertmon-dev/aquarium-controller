CREATE TABLE notification_preferences (
    channel text NOT NULL CHECK (channel IN ('email', 'sms', 'mobile_push', 'web_push')),
    topic text NOT NULL
        CHECK (topic IN ('telemetry_missing', 'telemetry_restored', 'leak', 'temperature', 'ph_latch')),
    enabled boolean NOT NULL,
    PRIMARY KEY (channel, topic)
);

INSERT INTO notification_preferences (channel, topic, enabled)
SELECT channel, 'telemetry_missing', telemetry_missing FROM notification_settings
UNION ALL
SELECT channel, 'telemetry_restored', telemetry_restored FROM notification_settings
UNION ALL
SELECT channel, topic, channel <> 'sms'
FROM notification_settings CROSS JOIN (VALUES ('leak'), ('temperature'), ('ph_latch')) AS added (topic);

DROP TABLE notification_settings;

CREATE TABLE telemetry_snapshots (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    observed_at timestamptz NOT NULL DEFAULT now(),
    payload jsonb NOT NULL
);

CREATE INDEX telemetry_snapshots_observed_at ON telemetry_snapshots (observed_at);
