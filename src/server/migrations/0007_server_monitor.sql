-- Server status for /admin/system/.

-- Host samples the scheduler takes every 5 minutes (CPU, load, memory,
-- disk, SoC temperature). Rows older than 14 days are deleted by the same
-- job. The newest row also shows that the scheduler is alive.
CREATE TABLE IF NOT EXISTS server_metric (
    taken_at timestamptz PRIMARY KEY,
    cpu_percent real,
    load1 real,
    load5 real,
    load15 real,
    mem_used int8,
    mem_total int8,
    swap_used int8,
    swap_total int8,
    disk_used int8,
    disk_total int8,
    temp_c real
);

-- Last run of each scheduler job (also manual `sync-*` runs). `ok` is NULL
-- while a run is in progress; `failures` counts failed runs since the last
-- success. `message` never contains API keys or URLs.
CREATE TABLE IF NOT EXISTS scheduler_job_status (
    job varchar(50) PRIMARY KEY,
    last_started_at timestamptz NOT NULL,
    last_finished_at timestamptz,
    last_success_at timestamptz,
    ok boolean,
    duration_ms int8,
    failures int4 NOT NULL DEFAULT 0,
    message text NOT NULL DEFAULT ''
);
