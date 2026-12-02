ALTER TABLE notification_settings
    ADD COLUMN channel text NOT NULL DEFAULT 'email'
        CHECK (channel IN ('email', 'sms', 'mobile_push', 'web_push')),
    DROP COLUMN singleton;
ALTER TABLE notification_settings ADD PRIMARY KEY (channel);

INSERT INTO notification_settings (channel, telemetry_missing, telemetry_restored)
VALUES ('sms', false, false), ('mobile_push', false, false), ('web_push', false, false);

CREATE TABLE push_subscriptions (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    channel text NOT NULL CHECK (channel IN ('mobile_push', 'web_push')),
    endpoint text NOT NULL,
    p256dh text,
    auth text,
    UNIQUE (channel, endpoint)
);
