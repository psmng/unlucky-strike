-- Months (of the last 12) in which a complex had a 매매, so the indexed set
-- favours steady demand over one burst. One new column, default 0; the
-- sync_apt_complexes job fills it on its next run.
ALTER TABLE projects_aptcomplex ADD COLUMN IF NOT EXISTS months_12m smallint NOT NULL DEFAULT 0;
