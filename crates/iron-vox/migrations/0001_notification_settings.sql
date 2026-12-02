CREATE TABLE notification_settings (
    singleton boolean PRIMARY KEY CHECK (singleton),
    telemetry_missing boolean NOT NULL DEFAULT true,
    telemetry_restored boolean NOT NULL DEFAULT true
);

INSERT INTO notification_settings (singleton) VALUES (true);
