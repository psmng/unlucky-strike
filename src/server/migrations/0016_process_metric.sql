-- Resident memory of the web and scheduler processes, written by each
-- process itself every 5 minutes (the containers cannot see each other's
-- /proc). Shown as charts on /admin/system/ to spot slow memory growth.
-- Rows older than 14 days are deleted by the same writers.
-- Revert: DROP TABLE process_metric;
CREATE TABLE IF NOT EXISTS process_metric (
    process varchar(20) NOT NULL,
    taken_at timestamptz NOT NULL,
    rss int8 NOT NULL,
    threads int4 NOT NULL,
    PRIMARY KEY (process, taken_at)
);
