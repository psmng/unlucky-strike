-- US figures now come from the agencies that make them (BLS, BEA, Treasury,
-- New York Fed, Federal Reserve Board, EIA) instead of FRED, whose terms allow
-- neither commercial use nor keeping its data in a database.
-- source: '' for Korean data and for old FRED rows, else the agency. The first
-- run of each feed (jobs/us_feeds.rs) fetches the whole period again and then
-- deletes that metric's old rows, so pages never go empty.
-- Undo: ALTER TABLE projects_macroobservation DROP COLUMN source;
ALTER TABLE projects_macroobservation ADD COLUMN IF NOT EXISTS source varchar(16) NOT NULL DEFAULT '';

-- Release dates copied from FRED. CPI and jobs dates are the table in
-- econ_calendar.rs; PCE dates come back from BEA with the next sync.
DELETE FROM projects_econ_release;
