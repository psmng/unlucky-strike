-- Releases of our own programs (now only "incoming"), as published on GitHub.
-- The hourly sync_releases job copies them here and /projects/incoming/ reads
-- this table, so a new release needs no change to the site. New table only;
-- nothing existing is changed. It can be dropped and filled again.
CREATE TABLE IF NOT EXISTS projects_softwarerelease (
    project varchar(40) NOT NULL,
    tag varchar(60) NOT NULL,
    published_at timestamptz NOT NULL,
    notes text NOT NULL DEFAULT '',          -- release notes as written on GitHub (Markdown)
    assets jsonb NOT NULL DEFAULT '[]'::jsonb, -- [{"name", "size" (bytes), "url"}]
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project, tag)
);
