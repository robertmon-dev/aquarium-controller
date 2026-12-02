ALTER TABLE notification_preferences DROP CONSTRAINT notification_preferences_topic_check;

ALTER TABLE notification_preferences ADD CONSTRAINT notification_preferences_topic_check
    CHECK (topic IN ('telemetry_missing', 'telemetry_restored', 'leak', 'temperature', 'ph_latch',
                     'heaters', 'water', 'automation', 'storage'));

INSERT INTO notification_preferences (channel, topic, enabled)
SELECT channel, topic, channel <> 'sms'
FROM (VALUES ('email'), ('sms'), ('mobile_push'), ('web_push')) AS channels (channel)
CROSS JOIN (VALUES ('heaters'), ('water'), ('automation'), ('storage')) AS added (topic);

ALTER TABLE notifications ADD COLUMN subject text;
