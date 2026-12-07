//! Traffic and search analytics for the admin dashboard (`/admin/analytics/`).
//!
//! `sync_analytics` signs in with a Google service account and stores, per
//! day, GA4 site totals, page views per page, sessions per source / medium,
//! AdSense revenue linked to GA4 (when there is a link), and Search Console
//! clicks / impressions / position per day, query and page. Each run
//! re-fetches the last few days (GA4 and Search Console both revise recent
//! data) and replaces those days in the tables; `backfill-analytics` fetches
//! a longer range once.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

use super::google::{self, ServiceAccount};
use crate::config::Config;

/// Days re-fetched by the daily run.
pub const DAILY_DAYS: i64 = 5;
/// Default and maximum for `backfill-analytics` (Search Console keeps 16 months).
pub const BACKFILL_DAYS: i64 = 90;
pub const MAX_DAYS: i64 = 480;
/// Rows older than this many days are deleted.
const KEEP_DAYS: i64 = 490;
/// Days per API request, to keep each response small for the Pi.
const CHUNK_DAYS: i64 = 7;

const GA_API: &str = "https://analyticsdata.googleapis.com/v1beta/properties";
const GSC_API: &str = "https://searchconsole.googleapis.com/webmasters/v3/sites";
const GA_PAGE_LIMIT: usize = 100_000;
const GSC_PAGE_LIMIT: usize = 25_000;
/// At most this many Search Console rows per request range (4 pages).
const GSC_MAX_ROWS: usize = 100_000;

pub const SOURCE_GA4: &str = "ga4";
pub const SOURCE_GSC: &str = "search_console";

/// Day range ending yesterday (KST): the last `days` complete days.
pub fn date_range(today: NaiveDate, days: i64) -> (NaiveDate, NaiveDate) {
    let days = days.clamp(1, MAX_DAYS);
    let end = today - Duration::days(1);
    (end - Duration::days(days - 1), end)
}

/// Split [start, end] into ranges of at most `size` days.
pub fn chunks(start: NaiveDate, end: NaiveDate, size: i64) -> Vec<(NaiveDate, NaiveDate)> {
    let mut out = Vec::new();
    let mut from = start;
    while from <= end {
        let to = (from + Duration::days(size - 1)).min(end);
        out.push((from, to));
        from = to + Duration::days(1);
    }
    out
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

// ----- GA4 Data API -----

/// One runReport result: (dimension values, metric values) rows.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub rows: Vec<(Vec<String>, Vec<f64>)>,
    pub row_count: usize,
    pub currency: String,
}

pub fn parse_ga_report(body: &Value) -> Result<Report, String> {
    let obj = body.as_object().ok_or("GA4 응답 형식이 올바르지 않습니다.")?;
    let rows = obj.get("rows").and_then(|r| r.as_array()).map(Vec::as_slice).unwrap_or(&[]);
    let values = |row: &Value, key: &str| -> Vec<Value> { row.get(key).and_then(|v| v.as_array()).cloned().unwrap_or_default() };
    let rows = rows
        .iter()
        .map(|row| {
            let dims =
                values(row, "dimensionValues").iter().map(|v| v.get("value").and_then(|s| s.as_str()).unwrap_or("").to_string()).collect();
            let metrics = values(row, "metricValues")
                .iter()
                .map(|v| v.get("value").and_then(|s| s.as_str()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0))
                .collect();
            (dims, metrics)
        })
        .collect::<Vec<_>>();
    let row_count = obj.get("rowCount").and_then(|v| v.as_u64()).map(|n| n as usize).unwrap_or(rows.len());
    let currency = obj.get("metadata").and_then(|m| m.get("currencyCode")).and_then(|v| v.as_str()).unwrap_or("").to_string();
    Ok(Report { rows, row_count, currency })
}

pub fn parse_ga_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y%m%d").ok()
}

struct Ga<'a> {
    http: &'a reqwest::Client,
    token: &'a str,
    property: &'a str,
}

impl Ga<'_> {
    async fn report(&self, start: NaiveDate, end: NaiveDate, dimensions: &[&str], metrics: &[&str]) -> Result<Report, String> {
        let url = format!("{GA_API}/{}:runReport", self.property);
        let mut all = Report::default();
        loop {
            let body = json!({
                "dateRanges": [{"startDate": start.to_string(), "endDate": end.to_string()}],
                "dimensions": dimensions.iter().map(|d| json!({"name": d})).collect::<Vec<_>>(),
                "metrics": metrics.iter().map(|m| json!({"name": m})).collect::<Vec<_>>(),
                "limit": GA_PAGE_LIMIT,
                "offset": all.rows.len(),
                "keepEmptyRows": false,
            });
            let value = post_json(self.http, &url, self.token, &body, "GA4").await?;
            let page = parse_ga_report(&value)?;
            let got = page.rows.len();
            all.row_count = page.row_count;
            if all.currency.is_empty() {
                all.currency = page.currency;
            }
            all.rows.extend(page.rows);
            if got == 0 || all.rows.len() >= all.row_count {
                return Ok(all);
            }
        }
    }
}

async fn post_json(http: &reqwest::Client, url: &str, token: &str, body: &Value, source: &str) -> Result<Value, String> {
    let response = http.post(url).bearer_auth(token).json(body).send().await.map_err(|e| {
        tracing::warn!("{source} request failed: {}", super::describe_error(e));
        format!("{source} API에 연결하지 못했습니다.")
    })?;
    read_json(response, source).await
}

async fn read_json(response: reqwest::Response, source: &str) -> Result<Value, String> {
    let status = response.status();
    let value: Value = response.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("{source} API 오류: {}", google::api_error(status.as_u16(), &value)));
    }
    Ok(value)
}

#[derive(Default, Debug, PartialEq)]
pub struct DayTotals {
    pub users: i64,
    pub new_users: i64,
    pub sessions: i64,
    pub engaged_sessions: i64,
    pub views: i64,
    pub engagement_seconds: f64,
}

#[derive(Default, Debug, PartialEq)]
pub struct PageRow {
    pub title: String,
    title_views: i64,
    pub views: i64,
    pub users: i64,
    pub sessions: i64,
    pub engagement_seconds: f64,
}

/// Page rows from a [date, pagePath, pageTitle] report, merged per
/// (date, path); the title is the one with the most views.
pub fn merge_pages(report: &Report) -> BTreeMap<(NaiveDate, String), PageRow> {
    let mut pages: BTreeMap<(NaiveDate, String), PageRow> = BTreeMap::new();
    for (dims, m) in &report.rows {
        let (Some(date), Some(path)) = (dims.first().and_then(|d| parse_ga_date(d)), dims.get(1)) else { continue };
        let title = dims.get(2).cloned().unwrap_or_default();
        let entry = pages.entry((date, truncate(path, 500))).or_default();
        let views = m.first().copied().unwrap_or(0.0) as i64;
        if views > entry.title_views || entry.title.is_empty() {
            entry.title = truncate(&title, 300);
            entry.title_views = views;
        }
        entry.views += views;
        entry.users += m.get(1).copied().unwrap_or(0.0) as i64;
        entry.sessions += m.get(2).copied().unwrap_or(0.0) as i64;
        entry.engagement_seconds += m.get(3).copied().unwrap_or(0.0);
    }
    pages
}

/// (revenue, impressions, clicks) per key from an ad report whose first
/// dimension is the date; None when the report has no rows at all (no
/// AdSense link) so the columns stay NULL rather than a false 0.
pub fn ad_map(report: &Report) -> Option<BTreeMap<(NaiveDate, String), (f64, i64, i64)>> {
    if report.rows.is_empty() {
        return None;
    }
    let mut map = BTreeMap::new();
    for (dims, m) in &report.rows {
        let Some(date) = dims.first().and_then(|d| parse_ga_date(d)) else { continue };
        let key = dims.get(1).map(|p| truncate(p, 500)).unwrap_or_default();
        let e: &mut (f64, i64, i64) = map.entry((date, key)).or_default();
        e.0 += m.first().copied().unwrap_or(0.0);
        e.1 += m.get(1).copied().unwrap_or(0.0) as i64;
        e.2 += m.get(2).copied().unwrap_or(0.0) as i64;
    }
    Some(map)
}

/// Fetch and store one GA4 range. Returns a note about ad data when the ad
/// report could not be read.
async fn sync_ga_range(db: &PgPool, ga: &Ga<'_>, start: NaiveDate, end: NaiveDate) -> Result<Option<String>, String> {
    let totals = ga
        .report(
            start,
            end,
            &["date"],
            &["activeUsers", "newUsers", "sessions", "engagedSessions", "screenPageViews", "userEngagementDuration"],
        )
        .await?;
    let pages = ga
        .report(start, end, &["date", "pagePath", "pageTitle"], &["screenPageViews", "activeUsers", "sessions", "userEngagementDuration"])
        .await?;
    let sources = ga
        .report(start, end, &["date", "sessionSource", "sessionMedium"], &["sessions", "engagedSessions", "activeUsers", "screenPageViews"])
        .await?;
    // Ad metrics need an AdSense link in GA4; without one the request still
    // works but returns no rows. An error here must not lose the rest.
    let mut ad_note = None;
    let ad_metrics = ["totalAdRevenue", "publisherAdImpressions", "publisherAdClicks"];
    let daily_ads = match ga.report(start, end, &["date"], &ad_metrics).await {
        Ok(r) => Some(r),
        Err(e) => {
            ad_note = Some(format!("광고 지표를 받지 못했습니다({e})."));
            None
        }
    };
    let page_ads = match &daily_ads {
        Some(r) if !r.rows.is_empty() => match ga.report(start, end, &["date", "pagePath"], &ad_metrics).await {
            Ok(r) => Some(r),
            Err(e) => {
                ad_note = Some(format!("페이지별 광고 지표를 받지 못했습니다({e})."));
                None
            }
        },
        _ => None,
    };
    store_ga(db, start, end, &GaData { totals, pages, sources, daily_ads, page_ads }).await?;
    Ok(ad_note)
}

/// The GA4 reports for one date range.
pub struct GaData {
    /// [date] x activeUsers, newUsers, sessions, engagedSessions, screenPageViews, userEngagementDuration
    pub totals: Report,
    /// [date, pagePath, pageTitle] x screenPageViews, activeUsers, sessions, userEngagementDuration
    pub pages: Report,
    /// [date, sessionSource, sessionMedium] x sessions, engagedSessions, activeUsers, screenPageViews
    pub sources: Report,
    /// [date] / [date, pagePath] x totalAdRevenue, publisherAdImpressions, publisherAdClicks; None if not read.
    pub daily_ads: Option<Report>,
    pub page_ads: Option<Report>,
}

/// Replace [start, end] in the GA4 tables with `data`.
pub async fn store_ga(db: &PgPool, start: NaiveDate, end: NaiveDate, data: &GaData) -> Result<(), String> {
    let GaData { totals, pages, sources, daily_ads, page_ads } = data;
    let currency = daily_ads.as_ref().map(|r| r.currency.clone()).filter(|c| !c.is_empty()).unwrap_or(totals.currency.clone());
    let daily_ads = daily_ads.as_ref().and_then(ad_map);
    let page_ads = page_ads.as_ref().and_then(ad_map);
    let now = Utc::now();
    let mut tx = db.begin().await.map_err(db_err)?;
    for table in ["analytics_ga_daily", "analytics_ga_page", "analytics_ga_source"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE date BETWEEN $1 AND $2")))
            .bind(start)
            .bind(end)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }

    // Site totals.
    let mut d = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    for (dims, m) in &totals.rows {
        let Some(date) = dims.first().and_then(|s| parse_ga_date(s)) else { continue };
        let ads = daily_ads.as_ref().map(|map| map.get(&(date, String::new())).copied().unwrap_or_default());
        let m = |i: usize| m.get(i).copied().unwrap_or(0.0);
        d.0.push(date);
        d.1.push(m(0) as i64);
        d.2.push(m(1) as i64);
        d.3.push(m(2) as i64);
        d.4.push(m(3) as i64);
        d.5.push(m(4) as i64);
        d.6.push(m(5));
        d.7.push(ads.map(|a| a.0));
        d.8.push(ads.map(|a| a.1));
        d.9.push(ads.map(|a| a.2));
    }
    sqlx::query(
        "INSERT INTO analytics_ga_daily
           (date, users, new_users, sessions, engaged_sessions, views, engagement_seconds, ad_revenue, ad_impressions, ad_clicks, currency, fetched_at)
         SELECT d, u, nu, s, es, v, e, r::numeric(14, 4), i, c, $11, $12
         FROM UNNEST($1::date[], $2::int8[], $3::int8[], $4::int8[], $5::int8[], $6::int8[], $7::float8[], $8::float8[], $9::int8[], $10::int8[])
           AS t(d, u, nu, s, es, v, e, r, i, c)",
    )
    .bind(&d.0)
    .bind(&d.1)
    .bind(&d.2)
    .bind(&d.3)
    .bind(&d.4)
    .bind(&d.5)
    .bind(&d.6)
    .bind(&d.7)
    .bind(&d.8)
    .bind(&d.9)
    .bind(truncate(&currency, 3))
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    // Pages.
    let mut p = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    for ((date, path), row) in merge_pages(pages) {
        let ads = page_ads.as_ref().map(|map| map.get(&(date, path.clone())).copied().unwrap_or_default());
        p.0.push(date);
        p.1.push(path);
        p.2.push(row.title);
        p.3.push(row.views);
        p.4.push(row.users);
        p.5.push(row.sessions);
        p.6.push(row.engagement_seconds);
        p.7.push(ads.map(|a| a.0));
        p.8.push(ads.map(|a| a.1));
    }
    sqlx::query(
        "INSERT INTO analytics_ga_page (date, page_path, title, views, users, sessions, engagement_seconds, ad_revenue, ad_impressions)
         SELECT d, p, t, v, u, s, e, r::numeric(14, 4), i
         FROM UNNEST($1::date[], $2::text[], $3::text[], $4::int8[], $5::int8[], $6::int8[], $7::float8[], $8::float8[], $9::int8[])
           AS x(d, p, t, v, u, s, e, r, i)",
    )
    .bind(&p.0)
    .bind(&p.1)
    .bind(&p.2)
    .bind(&p.3)
    .bind(&p.4)
    .bind(&p.5)
    .bind(&p.6)
    .bind(&p.7)
    .bind(&p.8)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    // Sources.
    let mut merged: BTreeMap<(NaiveDate, String, String), [i64; 4]> = BTreeMap::new();
    for (dims, m) in &sources.rows {
        let Some(date) = dims.first().and_then(|s| parse_ga_date(s)) else { continue };
        let source = truncate(dims.get(1).map(String::as_str).unwrap_or(""), 200);
        let medium = truncate(dims.get(2).map(String::as_str).unwrap_or(""), 100);
        let e = merged.entry((date, source, medium)).or_default();
        for (i, v) in e.iter_mut().enumerate() {
            *v += m.get(i).copied().unwrap_or(0.0) as i64;
        }
    }
    let mut s = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    for ((date, source, medium), v) in merged {
        s.0.push(date);
        s.1.push(source);
        s.2.push(medium);
        s.3.push(v[0]);
        s.4.push(v[1]);
        s.5.push(v[2]);
        s.6.push(v[3]);
    }
    sqlx::query(
        "INSERT INTO analytics_ga_source (date, source, medium, sessions, engaged_sessions, users, views)
         SELECT * FROM UNNEST($1::date[], $2::text[], $3::text[], $4::int8[], $5::int8[], $6::int8[], $7::int8[])",
    )
    .bind(&s.0)
    .bind(&s.1)
    .bind(&s.2)
    .bind(&s.3)
    .bind(&s.4)
    .bind(&s.5)
    .bind(&s.6)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

fn db_err(e: sqlx::Error) -> String {
    tracing::warn!("analytics db error: {e}");
    "DB 저장 중 오류가 났습니다.".into()
}

/// GA4 property id: digits only, with or without the `properties/` prefix.
pub fn normalize_property_id(raw: &str) -> Option<String> {
    let id = raw.trim().trim_start_matches("properties/");
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
}

async fn sync_ga(
    db: &PgPool,
    http: &reqwest::Client,
    token: &str,
    property: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<String, String> {
    let ga = Ga { http, token, property };
    let mut notes = Vec::new();
    for (from, to) in chunks(start, end, CHUNK_DAYS) {
        if let Some(note) = sync_ga_range(db, &ga, from, to).await? {
            notes.push(note);
        }
    }
    let mut message = format!("{start} ~ {end} 수집 완료.");
    if let Some(note) = notes.first() {
        message.push(' ');
        message.push_str(note);
    }
    Ok(message)
}

// ----- Search Console API -----

/// Search Console rows: (keys, clicks, impressions, position).
pub fn parse_gsc_rows(body: &Value) -> Vec<(Vec<String>, i64, i64, f64)> {
    body.get("rows")
        .and_then(|r| r.as_array())
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    let keys = row
                        .get("keys")
                        .and_then(|k| k.as_array())
                        .map(|k| k.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect())
                        .unwrap_or_default();
                    let num = |k: &str| row.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    (keys, num("clicks") as i64, num("impressions") as i64, num("position"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The Search Console property to read: the configured one, else the one
/// matching the site among those the service account can see
/// (domain property first, then the URL-prefix property).
pub fn pick_site(configured: &str, site_url: &str, sites: &[String]) -> Option<String> {
    if !configured.trim().is_empty() {
        return Some(configured.trim().to_string());
    }
    let host = site_url.trim_end_matches('/').split("://").nth(1).unwrap_or(site_url).trim_start_matches("www.").to_string();
    let candidates = [
        format!("sc-domain:{host}"),
        format!("https://{host}/"),
        format!("https://www.{host}/"),
        format!("http://{host}/"),
        format!("http://www.{host}/"),
    ];
    candidates.into_iter().find(|c| sites.contains(c)).or_else(|| (sites.len() == 1).then(|| sites[0].clone()))
}

async fn gsc_sites(http: &reqwest::Client, token: &str) -> Result<Vec<String>, String> {
    let response = http.get(GSC_API).bearer_auth(token).send().await.map_err(|e| {
        tracing::warn!("Search Console request failed: {}", super::describe_error(e));
        "Search Console API에 연결하지 못했습니다.".to_string()
    })?;
    let value = read_json(response, "Search Console").await?;
    Ok(value
        .get("siteEntry")
        .and_then(|s| s.as_array())
        .map(|list| {
            list.iter()
                .filter(|e| e.get("permissionLevel").and_then(|p| p.as_str()) != Some("siteUnverifiedUser"))
                .filter_map(|e| e.get("siteUrl").and_then(|u| u.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default())
}

async fn gsc_query(
    http: &reqwest::Client,
    token: &str,
    site: &str,
    start: NaiveDate,
    end: NaiveDate,
    dimensions: &[&str],
) -> Result<Vec<(Vec<String>, i64, i64, f64)>, String> {
    let site_enc = percent_encoding::utf8_percent_encode(site, percent_encoding::NON_ALPHANUMERIC);
    let url = format!("{GSC_API}/{site_enc}/searchAnalytics/query");
    let mut rows = Vec::new();
    loop {
        let body = json!({
            "startDate": start.to_string(),
            "endDate": end.to_string(),
            "dimensions": dimensions,
            "type": "web",
            "dataState": "all",
            "rowLimit": GSC_PAGE_LIMIT,
            "startRow": rows.len(),
        });
        let value = post_json(http, &url, token, &body, "Search Console").await?;
        let page = parse_gsc_rows(&value);
        let got = page.len();
        rows.extend(page);
        if got < GSC_PAGE_LIMIT || rows.len() >= GSC_MAX_ROWS {
            return Ok(rows);
        }
    }
}

async fn store_gsc_keyed(
    tx: &mut sqlx::PgConnection,
    table: &str,
    column: &str,
    rows: Vec<(Vec<String>, i64, i64, f64)>,
) -> Result<(), String> {
    let mut merged: BTreeMap<(NaiveDate, String), (i64, i64, f64)> = BTreeMap::new();
    for (keys, clicks, impressions, position) in rows {
        let (Some(date), Some(key)) = (keys.first().and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()), keys.get(1)) else {
            continue;
        };
        let e = merged.entry((date, truncate(key, 500))).or_default();
        // Keep position impression-weighted if truncation merged two keys.
        let total = e.1 + impressions;
        e.2 = if total > 0 { (e.2 * e.1 as f64 + position * impressions as f64) / total as f64 } else { position };
        e.0 += clicks;
        e.1 = total;
    }
    let mut v = (vec![], vec![], vec![], vec![], vec![]);
    for ((date, key), (c, i, p)) in merged {
        v.0.push(date);
        v.1.push(key);
        v.2.push(c);
        v.3.push(i);
        v.4.push(p);
    }
    let sql = format!(
        "INSERT INTO {table} (date, {column}, clicks, impressions, position)
         SELECT * FROM UNNEST($1::date[], $2::text[], $3::int8[], $4::int8[], $5::float8[])"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql)).bind(&v.0).bind(&v.1).bind(&v.2).bind(&v.3).bind(&v.4).execute(&mut *tx).await.map_err(db_err)?;
    Ok(())
}

async fn sync_gsc(
    db: &PgPool,
    http: &reqwest::Client,
    token: &str,
    site: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<String, String> {
    for (from, to) in chunks(start, end, CHUNK_DAYS) {
        let daily = gsc_query(http, token, site, from, to, &["date"]).await?;
        let queries = gsc_query(http, token, site, from, to, &["date", "query"]).await?;
        let pages = gsc_query(http, token, site, from, to, &["date", "page"]).await?;
        store_gsc(db, from, to, daily, queries, pages).await?;
    }
    Ok(format!("{site}: {start} ~ {end} 수집 완료."))
}

pub type GscRows = Vec<(Vec<String>, i64, i64, f64)>;

/// Replace [from, to] in the Search Console tables with rows for the
/// [date], [date, query] and [date, page] dimensions.
pub async fn store_gsc(
    db: &PgPool,
    from: NaiveDate,
    to: NaiveDate,
    daily: GscRows,
    queries: GscRows,
    pages: GscRows,
) -> Result<(), String> {
    let mut tx = db.begin().await.map_err(db_err)?;
    for table in ["analytics_gsc_daily", "analytics_gsc_query", "analytics_gsc_page"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE date BETWEEN $1 AND $2")))
            .bind(from)
            .bind(to)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    let mut d = (vec![], vec![], vec![], vec![]);
    for (keys, clicks, impressions, position) in daily {
        let Some(date) = keys.first().and_then(|k| NaiveDate::parse_from_str(k, "%Y-%m-%d").ok()) else { continue };
        d.0.push(date);
        d.1.push(clicks);
        d.2.push(impressions);
        d.3.push(position);
    }
    sqlx::query(
        "INSERT INTO analytics_gsc_daily (date, clicks, impressions, position, fetched_at)
         SELECT d, c, i, p, $5 FROM UNNEST($1::date[], $2::int8[], $3::int8[], $4::float8[]) AS t(d, c, i, p)",
    )
    .bind(&d.0)
    .bind(&d.1)
    .bind(&d.2)
    .bind(&d.3)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    store_gsc_keyed(&mut tx, "analytics_gsc_query", "query", queries).await?;
    store_gsc_keyed(&mut tx, "analytics_gsc_page", "page", pages).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

// ----- job -----

async fn record(db: &PgPool, source: &str, result: &Result<String, String>) {
    let (ok, message) = match result {
        Ok(m) => (true, m.as_str()),
        Err(m) => (false, m.as_str()),
    };
    let saved = sqlx::query(
        "INSERT INTO analytics_sync_status (source, last_run_at, last_success_at, ok, message)
         VALUES ($1, now(), CASE WHEN $2 THEN now() END, $2, $3)
         ON CONFLICT (source) DO UPDATE SET last_run_at = now(),
           last_success_at = CASE WHEN $2 THEN now() ELSE analytics_sync_status.last_success_at END,
           ok = $2, message = $3",
    )
    .bind(source)
    .bind(ok)
    .bind(message)
    .execute(db)
    .await;
    if let Err(e) = saved {
        tracing::warn!("could not save analytics sync status: {e}");
    }
    if ok {
        println!("{source}: {message}");
    } else {
        eprintln!("{source}: {message}");
    }
}

/// HTTP client for the analytics APIs: reports can take longer than the
/// 13 s used for the small finance APIs.
fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(90))
        .user_agent("unluckystrike/1.0")
        .build()
        .expect("http client")
}

/// Fetch the last `days` complete days. Missing settings are recorded on the
/// dashboard and are not an error (nothing to retry); API failures are.
pub async fn sync(db: &PgPool, config: &Config, days: i64) -> anyhow::Result<()> {
    let (start, end) = date_range(crate::util::today_kst(), days);
    let property = normalize_property_id(&config.ga4_property_id);
    let account = match ServiceAccount::from_env_value(&config.google_service_account_json) {
        Ok(a) => a,
        Err(message) => {
            record(db, SOURCE_GA4, &Err(message.clone())).await;
            record(db, SOURCE_GSC, &Err(message)).await;
            return Ok(());
        }
    };
    let http = client();
    let token = match account.access_token(&http, &[google::SCOPE_ANALYTICS, google::SCOPE_SEARCH_CONSOLE]).await {
        Ok(t) => t,
        Err(message) => {
            record(db, SOURCE_GA4, &Err(message.clone())).await;
            record(db, SOURCE_GSC, &Err(message.clone())).await;
            anyhow::bail!("{message}");
        }
    };
    let mut failed = Vec::new();

    let ga = match &property {
        None if config.ga4_property_id.trim().is_empty() => Err("GA4_PROPERTY_ID가 설정되지 않았습니다.".to_string()),
        None => Err("GA4_PROPERTY_ID는 숫자여야 합니다(측정 ID G-...가 아니라 속성 ID).".to_string()),
        Some(id) => {
            let r = sync_ga(db, &http, &token, id, start, end).await;
            if let Err(e) = &r {
                failed.push(e.clone());
            }
            r
        }
    };
    record(db, SOURCE_GA4, &ga).await;

    let gsc = async {
        let sites = if config.search_console_site.trim().is_empty() { gsc_sites(&http, &token).await? } else { Vec::new() };
        let site = pick_site(&config.search_console_site, &config.site_url, &sites).ok_or_else(|| {
            format!(
                "서비스 계정({})이 Search Console 속성의 사용자로 추가되지 않았거나, 속성을 고를 수 없습니다(SEARCH_CONSOLE_SITE로 지정).",
                account.client_email
            )
        })?;
        sync_gsc(db, &http, &token, &site, start, end).await
    }
    .await;
    if let Err(e) = &gsc {
        failed.push(e.clone());
    }
    record(db, SOURCE_GSC, &gsc).await;

    let cutoff = end - Duration::days(KEEP_DAYS);
    for table in [
        "analytics_ga_daily",
        "analytics_ga_page",
        "analytics_ga_source",
        "analytics_gsc_daily",
        "analytics_gsc_query",
        "analytics_gsc_page",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE date < $1"))).bind(cutoff).execute(db).await?;
    }
    anyhow::ensure!(failed.is_empty(), "{}", failed.join(" / "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn ranges_end_yesterday() {
        assert_eq!(date_range(d("2026-12-07"), 5), (d("2026-12-02"), d("2026-12-06")));
        assert_eq!(date_range(d("2026-12-07"), 0), (d("2026-12-06"), d("2026-12-06")));
        assert_eq!(date_range(d("2026-12-07"), 9999).0, d("2026-12-06") - Duration::days(MAX_DAYS - 1));
        assert_eq!(
            chunks(d("2026-12-01"), d("2026-12-16"), 7),
            vec![(d("2026-12-01"), d("2026-12-07")), (d("2026-12-08"), d("2026-12-14")), (d("2026-12-15"), d("2026-12-16"))]
        );
        assert!(chunks(d("2026-12-02"), d("2026-12-01"), 7).is_empty());
    }

    #[test]
    fn parses_ga_report_and_merges_pages() {
        let body = serde_json::json!({
            "dimensionHeaders": [{"name": "date"}, {"name": "pagePath"}, {"name": "pageTitle"}],
            "metricHeaders": [{"name": "screenPageViews", "type": "TYPE_INTEGER"}],
            "rows": [
                {"dimensionValues": [{"value": "20261205"}, {"value": "/projects/loan/"}, {"value": "대출 계산기"}],
                 "metricValues": [{"value": "120"}, {"value": "80"}, {"value": "90"}, {"value": "3600.5"}]},
                {"dimensionValues": [{"value": "20261205"}, {"value": "/projects/loan/"}, {"value": "옛 제목"}],
                 "metricValues": [{"value": "3"}, {"value": "2"}, {"value": "2"}, {"value": "10"}]},
                {"dimensionValues": [{"value": "(other)"}, {"value": "/x"}, {"value": ""}],
                 "metricValues": [{"value": "1"}, {"value": "1"}, {"value": "1"}, {"value": "1"}]}
            ],
            "rowCount": 3,
            "metadata": {"currencyCode": "KRW", "timeZone": "Asia/Seoul"}
        });
        let report = parse_ga_report(&body).unwrap();
        assert_eq!((report.row_count, report.currency.as_str()), (3, "KRW"));
        let pages = merge_pages(&report);
        assert_eq!(pages.len(), 1, "bad dates skipped");
        let page = &pages[&(d("2026-12-05"), "/projects/loan/".to_string())];
        assert_eq!((page.title.as_str(), page.views, page.users, page.sessions), ("대출 계산기", 123, 82, 92));
        assert!((page.engagement_seconds - 3610.5).abs() < 1e-9);
        assert_eq!(parse_ga_report(&serde_json::json!({"kind": "analyticsData#runReport"})).unwrap().rows.len(), 0);
        assert!(parse_ga_report(&serde_json::json!([])).is_err());
    }

    #[test]
    fn ads_absent_without_rows() {
        assert_eq!(ad_map(&Report::default()), None);
        let report = Report {
            rows: vec![(vec!["20261205".into()], vec![1234.5, 300.0, 4.0]), (vec!["20261206".into()], vec![10.0, 20.0, 0.0])],
            row_count: 2,
            currency: "KRW".into(),
        };
        let map = ad_map(&report).unwrap();
        assert_eq!(map[&(d("2026-12-05"), String::new())], (1234.5, 300, 4));
    }

    #[test]
    fn parses_gsc_and_picks_site() {
        let body = serde_json::json!({
            "rows": [{"keys": ["2026-12-05", "대출 계산기"], "clicks": 12.0, "impressions": 340.0, "ctr": 0.035, "position": 7.4}],
            "responseAggregationType": "byProperty"
        });
        let rows = parse_gsc_rows(&body);
        assert_eq!(rows, vec![(vec!["2026-12-05".to_string(), "대출 계산기".to_string()], 12, 340, 7.4)]);
        assert!(parse_gsc_rows(&serde_json::json!({})).is_empty());

        let sites = vec!["https://unluckystrike.com/".to_string(), "sc-domain:unluckystrike.com".to_string()];
        let site = "https://unluckystrike.com";
        assert_eq!(pick_site("", site, &sites).as_deref(), Some("sc-domain:unluckystrike.com"));
        assert_eq!(pick_site("", site, &sites[..1]).as_deref(), Some("https://unluckystrike.com/"));
        assert_eq!(pick_site(" https://x.com/ ", site, &[]).as_deref(), Some("https://x.com/"));
        assert_eq!(pick_site("", site, &["https://other.com/".into(), "https://b.com/".into()]), None);
        assert_eq!(pick_site("", site, &["https://www.unluckystrike.com/".into()]).as_deref(), Some("https://www.unluckystrike.com/"));
    }

    #[test]
    fn normalizes_property_ids() {
        assert_eq!(normalize_property_id(" 123456789 ").as_deref(), Some("123456789"));
        assert_eq!(normalize_property_id("properties/42").as_deref(), Some("42"));
        assert_eq!(normalize_property_id("G-Q1ZMP076V4"), None);
        assert_eq!(normalize_property_id(""), None);
    }
}
