-- "지금 실행" requests from /admin/system/jobs/<job>/. The web process
-- inserts a row; the scheduler polls every 10 seconds, marks it picked and
-- starts the job (or wakes its hourly retry wait). At most one pending
-- request per job. `outcome`: started, woke (a waiting retry ran at once),
-- busy (already running, skipped), unknown (job not registered), expired
-- (older than an hour when picked, e.g. the scheduler was down). Rows older
-- than 60 days are deleted when a new request is made.
CREATE TABLE IF NOT EXISTS scheduler_job_request (
    id bigserial PRIMARY KEY,
    job varchar(50) NOT NULL,
    requested_at timestamptz NOT NULL DEFAULT now(),
    requested_by varchar(150) NOT NULL DEFAULT '',
    picked_at timestamptz,
    outcome varchar(16)
);
CREATE UNIQUE INDEX IF NOT EXISTS scheduler_job_request_pending ON scheduler_job_request (job) WHERE picked_at IS NULL;
CREATE INDEX IF NOT EXISTS scheduler_job_request_job ON scheduler_job_request (job, requested_at DESC);
