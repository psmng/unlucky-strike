-- IPO pages: keep each offering after its subscription ends and store the
-- filing's offer details (price, shares, underwriters, use of funds).
ALTER TABLE projects_ipoevent ADD COLUMN IF NOT EXISTS corp_cls varchar(1) NOT NULL DEFAULT '';
ALTER TABLE projects_ipoevent ADD COLUMN IF NOT EXISTS details jsonb NOT NULL DEFAULT '{}'::jsonb;
CREATE INDEX IF NOT EXISTS projects_ipoevent_corp_code_idx ON projects_ipoevent (corp_code);
