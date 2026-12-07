-- Traffic and search analytics for the admin dashboard (/admin/analytics/),
-- collected daily by sync_analytics from the GA4 Data API and the Search
-- Console API. Pages read only these tables. Dates are the property's
-- reporting dates (KST). Rows older than about 16 months are pruned.

-- GA4 site totals per day. Ad columns are NULL when GA4 has no AdSense link
-- or the ad report failed.
CREATE TABLE IF NOT EXISTS analytics_ga_daily (
    date date PRIMARY KEY,
    users bigint NOT NULL DEFAULT 0,
    new_users bigint NOT NULL DEFAULT 0,
    sessions bigint NOT NULL DEFAULT 0,
    engaged_sessions bigint NOT NULL DEFAULT 0,
    views bigint NOT NULL DEFAULT 0,
    engagement_seconds double precision NOT NULL DEFAULT 0,
    ad_revenue numeric(14, 4),
    ad_impressions bigint,
    ad_clicks bigint,
    currency varchar(3) NOT NULL DEFAULT '',
    fetched_at timestamptz NOT NULL
);

-- GA4 per page path per day.
CREATE TABLE IF NOT EXISTS analytics_ga_page (
    date date NOT NULL,
    page_path varchar(500) NOT NULL,
    title varchar(300) NOT NULL DEFAULT '',
    views bigint NOT NULL DEFAULT 0,
    users bigint NOT NULL DEFAULT 0,
    sessions bigint NOT NULL DEFAULT 0,
    engagement_seconds double precision NOT NULL DEFAULT 0,
    ad_revenue numeric(14, 4),
    ad_impressions bigint,
    PRIMARY KEY (date, page_path)
);

-- GA4 sessions by source / medium per day.
CREATE TABLE IF NOT EXISTS analytics_ga_source (
    date date NOT NULL,
    source varchar(200) NOT NULL,
    medium varchar(100) NOT NULL,
    sessions bigint NOT NULL DEFAULT 0,
    engaged_sessions bigint NOT NULL DEFAULT 0,
    users bigint NOT NULL DEFAULT 0,
    views bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (date, source, medium)
);

-- Search Console totals per day (includes anonymized queries).
CREATE TABLE IF NOT EXISTS analytics_gsc_daily (
    date date PRIMARY KEY,
    clicks bigint NOT NULL DEFAULT 0,
    impressions bigint NOT NULL DEFAULT 0,
    position double precision NOT NULL DEFAULT 0,
    fetched_at timestamptz NOT NULL
);

-- Search Console per query per day. `position` is the average position.
CREATE TABLE IF NOT EXISTS analytics_gsc_query (
    date date NOT NULL,
    query varchar(500) NOT NULL,
    clicks bigint NOT NULL DEFAULT 0,
    impressions bigint NOT NULL DEFAULT 0,
    position double precision NOT NULL DEFAULT 0,
    PRIMARY KEY (date, query)
);

-- Search Console per landing page per day (page is the full URL).
CREATE TABLE IF NOT EXISTS analytics_gsc_page (
    date date NOT NULL,
    page varchar(500) NOT NULL,
    clicks bigint NOT NULL DEFAULT 0,
    impressions bigint NOT NULL DEFAULT 0,
    position double precision NOT NULL DEFAULT 0,
    PRIMARY KEY (date, page)
);

-- Outcome of the last sync per source ('ga4', 'search_console'), shown on the
-- dashboard. `message` never contains secrets.
CREATE TABLE IF NOT EXISTS analytics_sync_status (
    source varchar(30) PRIMARY KEY,
    last_run_at timestamptz NOT NULL,
    last_success_at timestamptz,
    ok boolean NOT NULL,
    message text NOT NULL DEFAULT ''
);
