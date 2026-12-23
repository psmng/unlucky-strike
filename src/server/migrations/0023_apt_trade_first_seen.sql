-- The day a 매매 first appeared in the 국토교통부 answer, so a page can tell
-- newly reported deals from old ones (a contract is reported up to 30 days
-- after it was signed). NULL = not known: every row stored before this
-- column, and months read for the first time (the history backfill).
-- One nullable column without a default, so no row is rewritten, and an index
-- over the known days only. To undo: DROP the index and the column.
ALTER TABLE projects_apttrade ADD COLUMN IF NOT EXISTS first_seen date;
CREATE INDEX IF NOT EXISTS projects_apttrade_first_seen_idx ON projects_apttrade (first_seen) WHERE first_seen IS NOT NULL;
