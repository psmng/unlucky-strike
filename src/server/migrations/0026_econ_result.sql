-- What each past event of the finance calendar brought (rate decisions, US
-- CPI, jobs and PCE, Korean GDP), collected by sync_econ_results. `period`
-- names the event within its kind (see econ_calendar::Event::period) and
-- `outcome` holds the figures as first published: later revisions of the
-- statistics do not change it. To undo: DROP TABLE projects_econ_result.
CREATE TABLE IF NOT EXISTS projects_econ_result (
    kind varchar(16) NOT NULL,
    period varchar(16) NOT NULL,
    event_date date NOT NULL,
    outcome jsonb NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (kind, period)
);
