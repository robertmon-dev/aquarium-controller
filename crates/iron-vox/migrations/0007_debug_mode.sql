ALTER TABLE notification_preferences DROP CONSTRAINT notification_preferences_topic_check;

ALTER TABLE notification_preferences ADD CONSTRAINT notification_preferences_topic_check
    CHECK (topic IN ('telemetry_missing', 'telemetry_restored', 'leak', 'temperature', 'ph_latch',
                     'heaters', 'water', 'automation', 'storage', 'debug'));

INSERT INTO notification_preferences (channel, topic, enabled)
SELECT channel, 'debug', channel <> 'sms'
FROM (VALUES ('email'), ('sms'), ('mobile_push'), ('web_push')) AS channels (channel);

ALTER TABLE notifications ADD COLUMN run_mode text NOT NULL DEFAULT 'normal'
    CHECK (run_mode IN ('normal', 'debug'));
