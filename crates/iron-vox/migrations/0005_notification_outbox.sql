ALTER TABLE notifications ADD COLUMN queued_at timestamptz;

UPDATE notifications SET queued_at = now();

CREATE INDEX notifications_waiting ON notifications (id) WHERE queued_at IS NULL;
