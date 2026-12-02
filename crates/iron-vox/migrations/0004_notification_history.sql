CREATE TYPE notification_status AS ENUM ('unread', 'read', 'archived');

CREATE TABLE notifications (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    kind text NOT NULL,
    celsius real,
    status notification_status NOT NULL DEFAULT 'unread',
    status_changed_at timestamptz
);

CREATE INDEX notifications_by_status ON notifications (status, id DESC);
