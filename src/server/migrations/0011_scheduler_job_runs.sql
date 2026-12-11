-- Run history for /admin/system/jobs/: one row per scheduler job run
-- (scheduled, hourly retry, catch-up after a restart, or manual `sync-*`).
-- `scheduler_job_status` keeps only the latest run; this keeps the recent
-- ones so the page can show past results, usual duration and success rate.
-- `ok` stays NULL while the run is in progress, and for good when the
-- process was stopped mid-run. Rows older than 60 days are deleted when a
-- new run starts. `message` never contains API keys or URLs.
CREATE TABLE IF NOT EXISTS scheduler_job_run (
    id bigserial PRIMARY KEY,
    job varchar(50) NOT NULL,
    trigger varchar(16) NOT NULL DEFAULT 'schedule',
    started_at timestamptz NOT NULL,
    finished_at timestamptz,
    ok boolean,
    duration_ms int8,
    message text NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS scheduler_job_run_job_started ON scheduler_job_run (job, started_at DESC);
CREATE INDEX IF NOT EXISTS scheduler_job_run_started ON scheduler_job_run (started_at);
