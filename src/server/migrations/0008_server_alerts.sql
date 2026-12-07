-- Server problems currently alerted to Discord (jobs/alerts.rs). A row is
-- added when a problem starts and deleted when it is resolved, so the
-- "resolved" message is sent once and restarts do not repeat alerts.
-- `last_sent_at` is NULL when the Discord message has not gone out yet.
CREATE TABLE IF NOT EXISTS server_alert (
    key varchar(100) PRIMARY KEY,
    title text NOT NULL,
    detail text NOT NULL DEFAULT '',
    started_at timestamptz NOT NULL,
    last_sent_at timestamptz
);
