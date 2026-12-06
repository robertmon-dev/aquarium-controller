ALTER TABLE notification_preferences DROP CONSTRAINT notification_preferences_topic_check;

ALTER TABLE notification_preferences ADD CONSTRAINT notification_preferences_topic_check
    CHECK (topic IN ('telemetry_missing', 'telemetry_restored', 'leak', 'temperature', 'ph_latch',
                     'heaters', 'water', 'automation', 'storage', 'debug', 'restarts'));

INSERT INTO notification_preferences (channel, topic, enabled)
SELECT channel, 'restarts', channel <> 'sms'
FROM (VALUES ('email'), ('sms'), ('mobile_push'), ('web_push')) AS channels (channel);

CREATE TABLE device_boots (
    boot_id bigint PRIMARY KEY,
    unexpected boolean NOT NULL,
    cause text,
    seen_at timestamptz NOT NULL
);
