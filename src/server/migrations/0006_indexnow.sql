-- Sitemap URLs already sent to IndexNow (Bing, Naver and the other IndexNow
-- engines) by sync_indexnow, with the sitemap lastmod sent ('' when the
-- sitemap has none). A URL is sent again only when its lastmod changed and
-- the last send is a week old. Drop the table to resend everything.
CREATE TABLE IF NOT EXISTS indexnow_submission (
    url text PRIMARY KEY,
    lastmod text NOT NULL DEFAULT '',
    submitted_at timestamptz NOT NULL
);
