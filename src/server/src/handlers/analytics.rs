//! /admin/analytics/: traffic, search and ad revenue from the tables that
//! `sync_analytics` fills (GA4 Data API, Search Console API). Reads the DB
//! only; never calls Google per request.

use chrono::{Datelike, Duration, Months, NaiveDate};
use serde_json::{Value as Json, json};

use crate::app::{HandlerResult, Req, Shared, render};
use crate::jobs::analytics::{SOURCE_GA4, SOURCE_GSC};

const PERIODS: &[i64] = &[7, 28, 90];
const DEFAULT_DAYS: i64 = 28;
/// Longer ranges are charted and listed by month.
const DAILY_MAX_DAYS: i64 = 100;

/// The range a view covers, from the query string.
#[derive(Clone, Debug, PartialEq)]
enum Range {
    /// `days=28`: the last days with data.
    Days(i64),
    /// `period=2026-12`, `period=2026`, `period=all`.
    Month(NaiveDate),
    Year(NaiveDate),
    All,
    /// `from=2026-11-01&to=2026-11-15`.
    Custom(NaiveDate, NaiveDate),
}

fn first_of(year: i32, month: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, 1)
}

impl Range {
    /// Anything unknown, or starting after `last` (yesterday), is the default.
    fn parse(get: impl Fn(&str) -> Option<String>, last: NaiveDate) -> Range {
        let date = |key: &str| get(key).and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok());
        let period = get("period").unwrap_or_default();
        let named = match (period.split_once('-'), period.as_str()) {
            (_, "all") => Some(Range::All),
            (Some((y, m)), _) => y.parse().ok().zip(m.parse().ok()).and_then(|(y, m)| first_of(y, m)).map(Range::Month),
            (None, y) => y.parse().ok().and_then(|y| first_of(y, 1)).map(Range::Year),
        };
        let custom = date("from").zip(date("to")).filter(|(from, to)| from <= to).map(|(from, to)| Range::Custom(from, to.min(last)));
        let days = get("days").and_then(|d| d.parse().ok()).filter(|d| PERIODS.contains(d)).map(Range::Days);
        custom
            .or(named)
            .filter(|r| match r {
                Range::Month(d) | Range::Year(d) | Range::Custom(d, _) => *d <= last && d.year() >= 2000,
                _ => true,
            })
            .or(days)
            .unwrap_or(Range::Days(DEFAULT_DAYS))
    }

    /// First and last day, up to `last`; `first` is the first stored day.
    fn dates(&self, first: Option<NaiveDate>, last: NaiveDate) -> (NaiveDate, NaiveDate) {
        match self {
            Range::Days(n) => (last - Duration::days(n - 1), last),
            Range::Month(d) => (*d, (*d + Months::new(1) - Duration::days(1)).min(last)),
            Range::Year(d) => (*d, (*d + Months::new(12) - Duration::days(1)).min(last)),
            Range::All => (first.unwrap_or(last).min(last), last),
            Range::Custom(from, to) => (*from, *to),
        }
    }

    /// The range [start, end] is compared with. `last_year`: the same days a
    /// year earlier, unless the range is longer than a year. Otherwise a
    /// month is compared with the month before (an unfinished one with as
    /// many days of it), a year with the year before, and the others with as
    /// many days right before.
    fn previous(&self, start: NaiveDate, end: NaiveDate, last_year: bool) -> (NaiveDate, NaiveDate) {
        let back = |months: u32| (start - Months::new(months), end - Months::new(months));
        let year = back(12);
        if (last_year || matches!(self, Range::Year(_))) && year.1 < start {
            return year;
        }
        if matches!(self, Range::Month(_)) {
            let month_end = start + Months::new(1) - Duration::days(1);
            let before = back(1);
            return if end == month_end { (before.0, start - Duration::days(1)) } else { before };
        }
        (start - Duration::days((end - start).num_days() + 1), start - Duration::days(1))
    }

    /// Query string that selects this range.
    fn query(&self) -> String {
        match self {
            Range::Days(n) => format!("days={n}"),
            Range::Month(d) => format!("period={}", d.format("%Y-%m")),
            Range::Year(d) => format!("period={}", d.year()),
            Range::All => "period=all".into(),
            Range::Custom(from, to) => format!("from={from}&to={to}"),
        }
    }
}

/// Months and years with stored days, newest first, for the period select.
fn stored_periods(first: Option<NaiveDate>, last: NaiveDate) -> (Vec<Json>, Vec<Json>) {
    let Some(first) = first.filter(|f| *f <= last) else { return (Vec::new(), Vec::new()) };
    let start = first.with_day(1).unwrap_or(first);
    let mut months: Vec<Json> = (0..)
        .map(|n| start + Months::new(n))
        .take_while(|d| *d <= last)
        .map(|d| json!({"value": d.format("%Y-%m").to_string(), "label": format!("{}년 {}월", d.year(), d.month())}))
        .collect();
    months.reverse();
    let years = (first.year()..=last.year()).rev().map(|y| json!({"value": y.to_string(), "label": format!("{y}년")})).collect();
    (months, years)
}

/// 1234567 -> "1,234,567".
pub fn group(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Seconds as "2분 05초" / "45초".
pub fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as i64;
    if s >= 60 { format!("{}분 {:02}초", s / 60, s % 60) } else { format!("{s}초") }
}

/// Money with the GA4 currency: whole won for KRW, cents otherwise.
pub fn money(amount: f64, currency: &str) -> String {
    match currency {
        "KRW" | "" => format!("₩{}", group(amount.round() as i64)),
        "USD" => format!("${}.{:02}", group(amount.trunc() as i64), ((amount.fract() * 100.0).round() as i64).abs()),
        other => format!("{other} {:.2}", amount),
    }
}

fn pct(part: f64, whole: f64) -> Option<f64> {
    (whole > 0.0).then(|| part / whole * 100.0)
}

/// Change from `before` to `now` in percent, rounded, None without a base.
pub fn change(now: f64, before: f64) -> Option<i64> {
    (before > 0.0).then(|| ((now - before) / before * 100.0).round() as i64)
}

/// Column chart for one series of (day or month, value): bars in a 720x160 box, with a
/// native tooltip per bar. Bars are at most 24 px wide with a 2 px gap.
pub fn bars(points: &[(String, f64)], label: &str, unit: &str) -> Json {
    const W: f64 = 720.0;
    const H: f64 = 140.0;
    const TOP: f64 = 12.0;
    let max = points.iter().map(|p| p.1).fold(0.0_f64, f64::max);
    let slot = if points.is_empty() { W } else { W / points.len() as f64 };
    let width = (slot - 2.0).clamp(1.0, 24.0);
    let bars: Vec<Json> = points
        .iter()
        .enumerate()
        .map(|(i, (date, v))| {
            let h = if max > 0.0 { (v / max * (H - TOP)).max(if *v > 0.0 { 1.0 } else { 0.0 }) } else { 0.0 };
            json!({
                "x": format!("{:.1}", i as f64 * slot + (slot - width) / 2.0),
                "y": format!("{:.1}", H - h),
                "w": format!("{width:.1}"),
                "h": format!("{h:.1}"),
                "tip": format!("{date} {label}: {}{unit}", group(v.round() as i64)),
            })
        })
        .collect();
    json!({
        "bars": bars,
        "max": group(max.round() as i64),
        "first": points.first().map(|p| p.0.as_str()).unwrap_or_default(),
        "last": points.last().map(|p| p.0.as_str()).unwrap_or_default(),
        "label": label,
    })
}

/// Change of a count for a table cell: "+1,234" / "-5", "" without one.
fn count_delta(now: i64, before: i64) -> Json {
    match now - before {
        0 => json!({"text": "", "dir": ""}),
        d if d > 0 => json!({"text": format!("+{}", group(d)), "dir": "up"}),
        d => json!({"text": group(d), "dir": "down"}),
    }
}

/// Change of the average position; a smaller position is better ("up").
fn position_delta(now: Option<f64>, before: Option<f64>) -> Json {
    let (Some(now), Some(before)) = (now, before) else { return json!({"text": "", "dir": ""}) };
    let d = ((before - now) * 10.0).round() / 10.0;
    if d == 0.0 {
        return json!({"text": "", "dir": ""});
    }
    json!({"text": format!("{}{:.1}", if d > 0.0 { "▲" } else { "▼" }, d.abs()), "dir": if d > 0.0 { "up" } else { "down" }})
}

/// Search Console numbers of a page or query in the period and in the one
/// before it (same length): clicks, impressions, average position.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
struct SearchRow {
    key: String,
    clicks: i64,
    impressions: i64,
    position: Option<f64>,
    prev_clicks: i64,
    prev_impressions: i64,
    prev_position: Option<f64>,
}

impl SearchRow {
    /// `compare`: whether the period before has data to compare with.
    fn json(&self, compare: bool) -> Json {
        let none = || json!({"text": "", "dir": ""});
        let position = |p: Option<f64>| p.map(|p| format!("{p:.1}")).unwrap_or_else(|| "-".into());
        json!({
            "key": self.key, "clicks": group(self.clicks), "impressions": group(self.impressions),
            "ctr": format!("{:.1}%", pct(self.clicks as f64, self.impressions as f64).unwrap_or(0.0)),
            "position": position(self.position),
            "clicks_delta": if compare { count_delta(self.clicks, self.prev_clicks) } else { none() },
            "impressions_delta": if compare { count_delta(self.impressions, self.prev_impressions) } else { none() },
            "position_delta": position_delta(self.position, self.prev_position),
            "state": if !compare { "" } else if self.prev_impressions == 0 { "new" } else if self.impressions == 0 { "gone" } else { "" },
        })
    }
}

/// What the rising and falling pages are ranked by.
const MOVES: &[(&str, &str)] = &[("impressions", "노출"), ("clicks", "클릭")];
/// Smaller impression changes are noise.
const MIN_IMPRESSION_MOVE: i64 = 10;
const MOVERS: usize = 15;

/// The pages that gained and lost the most, largest change first.
fn movers(rows: &[SearchRow], by_clicks: bool) -> (Vec<SearchRow>, Vec<SearchRow>) {
    let clicks = |r: &SearchRow| r.clicks - r.prev_clicks;
    let impressions = |r: &SearchRow| r.impressions - r.prev_impressions;
    let key = |r: &SearchRow| if by_clicks { (clicks(r), impressions(r)) } else { (impressions(r), clicks(r)) };
    let least = if by_clicks { 1 } else { MIN_IMPRESSION_MOVE };
    let mut up: Vec<SearchRow> = rows.iter().filter(|r| key(r).0 >= least).cloned().collect();
    let mut down: Vec<SearchRow> = rows.iter().filter(|r| key(r).0 <= -least).cloned().collect();
    up.sort_by_key(|r| std::cmp::Reverse(key(r)));
    down.sort_by_key(key);
    up.truncate(MOVERS);
    down.truncate(MOVERS);
    (up, down)
}

type GaTotals = (i64, i64, i64, i64, f64, Option<f64>, Option<i64>, Option<i64>, String);

async fn ga_totals(app: &Shared, start: NaiveDate, end: NaiveDate) -> anyhow::Result<GaTotals> {
    Ok(sqlx::query_as(
        "SELECT coalesce(sum(users), 0)::int8, coalesce(sum(sessions), 0)::int8, coalesce(sum(engaged_sessions), 0)::int8,
                coalesce(sum(views), 0)::int8, coalesce(sum(engagement_seconds), 0)::float8,
                sum(ad_revenue)::float8, sum(ad_impressions)::int8, sum(ad_clicks)::int8, coalesce(max(currency), '')
         FROM analytics_ga_daily WHERE date BETWEEN $1 AND $2",
    )
    .bind(start)
    .bind(end)
    .fetch_one(&app.db)
    .await?)
}

async fn gsc_totals(app: &Shared, start: NaiveDate, end: NaiveDate) -> anyhow::Result<(i64, i64, Option<f64>)> {
    Ok(sqlx::query_as(
        "SELECT coalesce(sum(clicks), 0)::int8, coalesce(sum(impressions), 0)::int8,
                (sum(position * impressions) / nullif(sum(impressions), 0))::float8
         FROM analytics_gsc_daily WHERE date BETWEEN $1 AND $2",
    )
    .bind(start)
    .bind(end)
    .fetch_one(&app.db)
    .await?)
}

fn tile(label: &str, value: String, now: f64, before: f64, note: &str, lower_is_better: bool) -> Json {
    let delta = change(now, before);
    let good = delta.map(|d| if lower_is_better { d < 0 } else { d > 0 });
    json!({"label": label, "value": value, "delta": delta, "good": good, "note": note})
}

/// (day, views, users, search clicks, impressions, ad revenue).
type DayRow = (NaiveDate, i64, i64, i64, i64, Option<f64>);

/// Days summed per month, dated with its first day in the range.
fn monthly(days: &[DayRow]) -> Vec<DayRow> {
    days.chunk_by(|a, b| (a.0.year(), a.0.month()) == (b.0.year(), b.0.month()))
        .map(|m| {
            let sum = |f: fn(&DayRow) -> i64| m.iter().map(f).sum::<i64>();
            let revenue = m.iter().filter_map(|r| r.5).reduce(|a, b| a + b);
            (m[0].0, sum(|r| r.1), sum(|r| r.2), sum(|r| r.3), sum(|r| r.4), revenue)
        })
        .collect()
}

pub async fn dashboard(app: &Shared, req: Req) -> HandlerResult {
    let yesterday = crate::util::today_kst() - Duration::days(1);
    let range = Range::parse(|key| req.get(key).map(str::to_string), yesterday);
    let last_year = req.get("vs") == Some("year");
    let latest: (Option<NaiveDate>, Option<NaiveDate>) = sqlx::query_as(
        "SELECT (SELECT max(date) FROM analytics_ga_daily), (SELECT max(date) FROM analytics_gsc_daily WHERE impressions > 0)",
    )
    .fetch_one(&app.db)
    .await?;
    // First stored days: a comparison reaching further back is not complete.
    let first: (Option<NaiveDate>, Option<NaiveDate>) =
        sqlx::query_as("SELECT (SELECT min(date) FROM analytics_ga_daily), (SELECT min(date) FROM analytics_gsc_daily)")
            .fetch_one(&app.db)
            .await?;
    let stored_from = first.0.into_iter().chain(first.1).min();
    let (start, end) = range.dates(stored_from, yesterday);
    let (prev_start, prev_end) = range.previous(start, end, last_year);
    // Search Console data arrives 2-3 days late: its period ends at its last
    // day with data, so the comparison is not skewed by the empty days.
    let gsc_last = latest.1.filter(|d| *d >= start).map_or(end, |d| d.min(end));
    let (gsc_start, gsc_end) = match range {
        Range::Days(_) => range.dates(stored_from, gsc_last),
        _ => (start, gsc_last),
    };
    let (gsc_prev_start, gsc_prev_end) = range.previous(gsc_start, gsc_end, last_year);
    // Without any stored day in the period before there is nothing to compare.
    let ga_compare = first.0.is_some_and(|d| d <= prev_end);
    let gsc_compare = first.1.is_some_and(|d| d <= gsc_prev_end);
    let by_clicks = req.get("by") == Some("clicks");

    let ga = ga_totals(app, start, end).await?;
    let ga_prev = ga_totals(app, prev_start, prev_end).await?;
    let gsc = gsc_totals(app, gsc_start, gsc_end).await?;
    let gsc_prev = gsc_totals(app, gsc_prev_start, gsc_prev_end).await?;
    let currency = if ga.8.is_empty() { ga_prev.8.clone() } else { ga.8.clone() };

    let avg_engagement = |t: &GaTotals| if t.0 > 0 { t.4 / t.0 as f64 } else { 0.0 };
    let engaged_rate = |t: &GaTotals| pct(t.2 as f64, t.1 as f64).unwrap_or(0.0);
    let ctr = |t: &(i64, i64, Option<f64>)| pct(t.0 as f64, t.1 as f64).unwrap_or(0.0);
    let mut tiles = vec![
        tile("페이지뷰", group(ga.3), ga.3 as f64, ga_prev.3 as f64, "", false),
        tile("사용자", group(ga.0), ga.0 as f64, ga_prev.0 as f64, "일별 활성 사용자 합", false),
        tile("세션", group(ga.1), ga.1 as f64, ga_prev.1 as f64, "", false),
        tile("참여율", format!("{:.1}%", engaged_rate(&ga)), engaged_rate(&ga), engaged_rate(&ga_prev), "참여 세션 / 세션", false),
        tile("사용자당 참여 시간", duration(avg_engagement(&ga)), avg_engagement(&ga), avg_engagement(&ga_prev), "", false),
        tile("검색 클릭", group(gsc.0), gsc.0 as f64, gsc_prev.0 as f64, "Google 검색", false),
        tile("검색 노출", group(gsc.1), gsc.1 as f64, gsc_prev.1 as f64, "", false),
        tile("검색 CTR", format!("{:.2}%", ctr(&gsc)), ctr(&gsc), ctr(&gsc_prev), "", false),
        tile(
            "평균 순위",
            gsc.2.map(|p| format!("{p:.1}")).unwrap_or_else(|| "-".into()),
            gsc.2.unwrap_or(0.0),
            gsc_prev.2.unwrap_or(0.0),
            "낮을수록 좋음",
            true,
        ),
    ];
    let has_ads = ga.5.is_some() || ga_prev.5.is_some();
    if has_ads {
        let revenue = ga.5.unwrap_or(0.0);
        let rpm = if ga.3 > 0 { revenue / ga.3 as f64 * 1000.0 } else { 0.0 };
        let prev_rpm = if ga_prev.3 > 0 { ga_prev.5.unwrap_or(0.0) / ga_prev.3 as f64 * 1000.0 } else { 0.0 };
        tiles.push(tile("광고 수익", money(revenue, &currency), revenue, ga_prev.5.unwrap_or(0.0), "GA4에 연결된 AdSense", false));
        tiles.push(tile("페이지 RPM", money(rpm, &currency), rpm, prev_rpm, "1,000 페이지뷰당 수익", false));
        tiles.push(tile(
            "광고 노출",
            group(ga.6.unwrap_or(0)),
            ga.6.unwrap_or(0) as f64,
            ga_prev.6.unwrap_or(0) as f64,
            &format!("클릭 {}", group(ga.7.unwrap_or(0))),
            false,
        ));
    }

    // Daily series, one row per day even without data.
    let daily: Vec<DayRow> = sqlx::query_as(
        "SELECT d::date, coalesce(g.views, 0)::int8, coalesce(g.users, 0)::int8, coalesce(s.clicks, 0)::int8,
                coalesce(s.impressions, 0)::int8, g.ad_revenue::float8
         FROM generate_series($1::date, $2::date, interval '1 day') d
         LEFT JOIN analytics_ga_daily g ON g.date = d::date
         LEFT JOIN analytics_gsc_daily s ON s.date = d::date
         ORDER BY d",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&app.db)
    .await?;
    let by_month = (end - start).num_days() >= DAILY_MAX_DAYS;
    let daily = if by_month { monthly(&daily) } else { daily };
    let tick = if by_month {
        "%Y-%m"
    } else if start.year() == end.year() {
        "%m-%d"
    } else {
        "%Y-%m-%d"
    };
    let points = |value: fn(&DayRow) -> i64| daily.iter().map(|r| (r.0.format(tick).to_string(), value(r) as f64)).collect::<Vec<_>>();
    let charts = vec![bars(&points(|r| r.1), "페이지뷰", ""), bars(&points(|r| r.3), "검색 클릭", "")];
    let daily_rows: Vec<Json> = daily
        .iter()
        .rev()
        .map(|r| {
            json!({
                "date": if by_month { r.0.format(tick).to_string() } else { format!("{} ({})", r.0.format(tick), r.0.format("%a")) },
                "views": group(r.1), "users": group(r.2), "clicks": group(r.3), "impressions": group(r.4),
                "revenue": r.5.map(|v| money(v, &currency)),
            })
        })
        .collect();

    // Pages, with Search Console clicks matched by path.
    let pages: Vec<(String, String, i64, i64, f64, Option<f64>, i64, i64, i64)> = sqlx::query_as(
        "WITH ga AS (
           SELECT page_path, (array_agg(title ORDER BY views DESC))[1] AS title, sum(views)::int8 AS views,
                  sum(users)::int8 AS users, sum(engagement_seconds)::float8 AS secs, sum(ad_revenue)::float8 AS revenue
           FROM analytics_ga_page WHERE date BETWEEN $1 AND $2 GROUP BY page_path ORDER BY views DESC LIMIT 40),
         sc AS (
           SELECT regexp_replace(page, '^https?://[^/]+', '') AS path, sum(clicks)::int8 AS clicks, sum(impressions)::int8 AS impressions
           FROM analytics_gsc_page WHERE date BETWEEN $3 AND $4 GROUP BY 1),
         prev AS (
           SELECT page_path, sum(views)::int8 AS views FROM analytics_ga_page WHERE date BETWEEN $5 AND $6 GROUP BY 1)
         SELECT ga.page_path, ga.title, ga.views, ga.users, ga.secs, ga.revenue, coalesce(sc.clicks, 0)::int8, coalesce(sc.impressions, 0)::int8,
                coalesce(prev.views, 0)::int8
         FROM ga LEFT JOIN sc ON sc.path = ga.page_path LEFT JOIN prev ON prev.page_path = ga.page_path ORDER BY ga.views DESC",
    )
    .bind(start)
    .bind(end)
    .bind(gsc_start)
    .bind(gsc_end)
    .bind(prev_start)
    .bind(prev_end)
    .fetch_all(&app.db)
    .await?;
    let pages: Vec<Json> = pages
        .into_iter()
        .map(|(path, title, views, users, secs, revenue, clicks, impressions, prev_views)| {
            json!({
                "path": path, "title": title, "views": group(views), "views_delta": count_delta(views, if ga_compare { prev_views } else { views }), "users": group(users),
                "engagement": duration(if users > 0 { secs / users as f64 } else { 0.0 }),
                "revenue": revenue.map(|r| money(r, &currency)),
                "rpm": revenue.filter(|_| views > 0).map(|r| money(r / views as f64 * 1000.0, &currency)),
                "clicks": group(clicks), "impressions": group(impressions),
            })
        })
        .collect();

    let sources: Vec<(String, String, i64, i64, i64)> = sqlx::query_as(
        "SELECT source, medium, sum(sessions)::int8, sum(engaged_sessions)::int8, sum(views)::int8
         FROM analytics_ga_source WHERE date BETWEEN $1 AND $2
         GROUP BY source, medium ORDER BY 3 DESC LIMIT 20",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&app.db)
    .await?;
    let total_sessions = ga.1.max(1) as f64;
    let sources: Vec<Json> = sources
        .into_iter()
        .map(|(source, medium, sessions, engaged, views)| {
            json!({
                "source": source, "medium": medium, "sessions": group(sessions),
                "share": format!("{:.1}%", sessions as f64 / total_sessions * 100.0),
                "engaged": format!("{:.0}%", pct(engaged as f64, sessions as f64).unwrap_or(0.0)),
                "views": group(views),
            })
        })
        .collect();

    // Current and previous period side by side; only keys seen now.
    let grouped = |table: &str, column: &str, filter: &str, order: &str, limit: i64| {
        format!(
            "WITH t AS (
               SELECT {column} AS key,
                      coalesce(sum(clicks) FILTER (WHERE date >= $2), 0)::int8 AS clicks,
                      coalesce(sum(impressions) FILTER (WHERE date >= $2), 0)::int8 AS impressions,
                      (sum(position * impressions) FILTER (WHERE date >= $2)
                         / nullif(sum(impressions) FILTER (WHERE date >= $2), 0))::float8 AS position,
                      coalesce(sum(clicks) FILTER (WHERE date < $2), 0)::int8 AS prev_clicks,
                      coalesce(sum(impressions) FILTER (WHERE date < $2), 0)::int8 AS prev_impressions,
                      (sum(position * impressions) FILTER (WHERE date < $2)
                         / nullif(sum(impressions) FILTER (WHERE date < $2), 0))::float8 AS prev_position
               FROM {table} WHERE date BETWEEN $1 AND $4 OR date BETWEEN $2 AND $3 GROUP BY {column})
             SELECT * FROM t WHERE impressions > 0 {filter} ORDER BY {order} LIMIT {limit}"
        )
    };
    let fetch = |sql: String| async move {
        sqlx::query_as::<_, SearchRow>(sqlx::AssertSqlSafe(sql))
            .bind(gsc_prev_start)
            .bind(gsc_start)
            .bind(gsc_end)
            .bind(gsc_prev_end)
            .fetch_all(&app.db)
            .await
            .map(|rows| rows.iter().map(|r| r.json(gsc_compare)).collect::<Vec<Json>>())
    };
    let queries = fetch(grouped("analytics_gsc_query", "query", "", "clicks DESC, impressions DESC", 50)).await?;
    // Queries already shown on page 1-2 with few clicks: better titles and
    // descriptions (or a dedicated page) can lift them.
    let chances = fetch(grouped(
        "analytics_gsc_query",
        "query",
        "AND impressions >= 20 AND position BETWEEN 3.5 AND 20 AND clicks::float8 / impressions < 0.05",
        "impressions DESC",
        25,
    ))
    .await?;
    let gsc_pages = fetch(grouped("analytics_gsc_page", "page", "", "clicks DESC, impressions DESC", 30)).await?;

    // Rising and falling pages, by path: Search Console lists http, www and
    // "#section" addresses of a page separately.
    let changes: Vec<SearchRow> = sqlx::query_as(
        "WITH raw AS (
           SELECT page, date >= $2 AS now, sum(clicks) AS clicks, sum(impressions) AS impressions, sum(position * impressions) AS weighted
           FROM analytics_gsc_page WHERE date BETWEEN $1 AND $4 OR date BETWEEN $2 AND $3 GROUP BY 1, 2)
         SELECT regexp_replace(page, '^https?://[^/]+|#.*$', '', 'g') AS key,
                coalesce(sum(clicks) FILTER (WHERE now), 0)::int8 AS clicks,
                coalesce(sum(impressions) FILTER (WHERE now), 0)::int8 AS impressions,
                (sum(weighted) FILTER (WHERE now) / nullif(sum(impressions) FILTER (WHERE now), 0))::float8 AS position,
                coalesce(sum(clicks) FILTER (WHERE NOT now), 0)::int8 AS prev_clicks,
                coalesce(sum(impressions) FILTER (WHERE NOT now), 0)::int8 AS prev_impressions,
                (sum(weighted) FILTER (WHERE NOT now) / nullif(sum(impressions) FILTER (WHERE NOT now), 0))::float8 AS prev_position
         FROM raw GROUP BY 1",
    )
    .bind(gsc_prev_start)
    .bind(gsc_start)
    .bind(gsc_end)
    .bind(gsc_prev_end)
    .fetch_all(&app.db)
    .await?;
    let (up, down) = if gsc_compare { movers(&changes, by_clicks) } else { (Vec::new(), Vec::new()) };
    let paths: Vec<&str> = up.iter().chain(&down).map(|r| r.key.as_str()).collect();
    let titles: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (page_path) page_path, title FROM analytics_ga_page
         WHERE page_path = ANY($1) AND title <> '' AND date BETWEEN $2 AND $3 ORDER BY page_path, date DESC",
    )
    .bind(&paths)
    .bind(gsc_prev_start)
    .bind(end)
    .fetch_all(&app.db)
    .await?;
    let mover_rows = |rows: &[SearchRow]| -> Vec<Json> {
        rows.iter()
            .map(|r| {
                let mut row = r.json(true);
                row["title"] = json!(titles.iter().find(|(p, _)| *p == r.key).map(|(_, t)| t.trim_end_matches(" - Unlucky Strike")));
                row
            })
            .collect()
    };

    let status: Vec<(String, chrono::DateTime<chrono::Utc>, Option<chrono::DateTime<chrono::Utc>>, bool, String)> =
        sqlx::query_as("SELECT source, last_run_at, last_success_at, ok, message FROM analytics_sync_status").fetch_all(&app.db).await?;
    let (months, years) = stored_periods(stored_from, yesterday);
    let status: Vec<Json> = [(SOURCE_GA4, "GA4"), (SOURCE_GSC, "Search Console")]
        .iter()
        .map(|(key, name)| match status.iter().find(|s| s.0 == *key) {
            Some((_, run, success, ok, message)) => json!({
                "name": name, "ok": ok, "message": message,
                "run": crate::util::kst(run), "success": success.as_ref().map(crate::util::kst),
            }),
            None => json!({"name": name, "ok": false, "message": "아직 수집한 적이 없습니다.", "run": null, "success": null}),
        })
        .collect();
    render(
        app,
        &req,
        "admin/analytics.html",
        json!({
            "range": range.query(),
            "vs": if last_year { "year" } else { "" },
            "periods": PERIODS.iter().map(|d| json!({"query": format!("days={d}"), "label": format!("{d}일")})).collect::<Vec<_>>(),
            "months": months,
            "years": years,
            "stored_from": stored_from.map(|d| d.to_string()),
            "by_month": by_month,
            "start": start.to_string(),
            "end": end.to_string(),
            "prev_start": prev_start.to_string(),
            "prev_end": prev_end.to_string(),
            "gsc_start": gsc_start.to_string(),
            "gsc_end": gsc_end.to_string(),
            "gsc_shifted": gsc_end != end,
            "tiles": tiles,
            "has_ads": has_ads,
            "currency": currency,
            "charts": charts,
            "movers": [
                {"title": "오른 페이지", "rows": mover_rows(&up)},
                {"title": "내린 페이지", "rows": mover_rows(&down)},
            ],
            "moves": MOVES.iter().map(|(key, label)| json!({"key": key, "label": label})).collect::<Vec<_>>(),
            "by": if by_clicks { "clicks" } else { "impressions" },
            "gsc_prev_start": gsc_prev_start.to_string(),
            "gsc_prev_end": gsc_prev_end.to_string(),
            "ga_compare": ga_compare,
            "gsc_compare": gsc_compare,
            "ga_first": first.0.filter(|d| ga_compare && *d > prev_start).map(|d| d.to_string()),
            "gsc_first": first.1.filter(|d| gsc_compare && *d > gsc_prev_start).map(|d| d.to_string()),
            "daily": daily_rows,
            "pages": pages,
            "sources": sources,
            "queries": queries,
            "chances": chances,
            "gsc_pages": gsc_pages,
            "status": status,
            "latest_ga": latest.0.map(|d| d.to_string()),
            "latest_gsc": latest.1.map(|d| d.to_string()),
            "has_data": ga.3 > 0 || gsc.1 > 0,
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1000), "1,000");
        assert_eq!(group(-1234567), "-1,234,567");
        assert_eq!(duration(125.4), "2분 05초");
        assert_eq!(duration(42.0), "42초");
        assert_eq!(money(12345.6, "KRW"), "₩12,346");
        assert_eq!(money(1234.5, "USD"), "$1,234.50");
        assert_eq!(change(120.0, 100.0), Some(20));
        assert_eq!(change(5.0, 0.0), None);
    }

    fn search_row(key: &str, now: (i64, i64), before: (i64, i64)) -> SearchRow {
        SearchRow {
            key: key.into(),
            clicks: now.0,
            impressions: now.1,
            position: (now.1 > 0).then_some(8.0),
            prev_clicks: before.0,
            prev_impressions: before.1,
            prev_position: (before.1 > 0).then_some(9.5),
        }
    }

    #[test]
    fn ranks_rising_and_falling_pages() {
        let rows = [
            search_row("/a/", (5, 100), (1, 300)),
            search_row("/new/", (0, 500), (0, 0)),
            search_row("/gone/", (0, 0), (3, 40)),
            search_row("/noise/", (2, 105), (2, 100)),
        ];
        let keys = |rows: &[SearchRow]| rows.iter().map(|r| r.key.clone()).collect::<Vec<_>>();
        let (up, down) = movers(&rows, false);
        assert_eq!((keys(&up), keys(&down)), (vec!["/new/".to_string()], vec!["/a/".to_string(), "/gone/".to_string()]));
        let (up, down) = movers(&rows, true);
        assert_eq!((keys(&up), keys(&down)), (vec!["/a/".to_string()], vec!["/gone/".to_string()]));
        assert_eq!((rows[1].json(true)["state"].as_str(), rows[2].json(true)["state"].as_str()), (Some("new"), Some("gone")));
        assert_eq!(rows[2].json(true)["position"], "-");
        let alone = rows[1].json(false);
        assert_eq!((alone["state"].as_str(), alone["impressions_delta"]["text"].as_str()), (Some(""), Some("")), "nothing to compare with");
    }

    #[test]
    fn describes_changes() {
        assert_eq!(count_delta(1500, 200), json!({"text": "+1,300", "dir": "up"}));
        assert_eq!(count_delta(2, 7), json!({"text": "-5", "dir": "down"}));
        assert_eq!(count_delta(7, 7)["text"], "");
        assert_eq!(position_delta(Some(8.0), Some(9.5)), json!({"text": "▲1.5", "dir": "up"}), "a smaller position is better");
        assert_eq!(position_delta(Some(9.5), Some(8.0)), json!({"text": "▼1.5", "dir": "down"}));
        assert_eq!(position_delta(Some(8.01), Some(8.0))["text"], "");
        assert_eq!(position_delta(None, Some(8.0))["text"], "");
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn parse(query: &str) -> Range {
        let get = |key: &str| query.split('&').find_map(|p| p.strip_prefix(&format!("{key}="))).map(str::to_string);
        Range::parse(get, d("2026-12-23"))
    }

    #[test]
    fn reads_the_range() {
        assert_eq!(parse(""), Range::Days(28));
        assert_eq!(parse("days=90"), Range::Days(90));
        assert_eq!(parse("period=2026-11"), Range::Month(d("2026-11-01")));
        assert_eq!(parse("period=2025"), Range::Year(d("2025-01-01")));
        assert_eq!(parse("period=all"), Range::All);
        assert_eq!(parse("from=2026-10-05&to=2027-01-01"), Range::Custom(d("2026-10-05"), d("2026-12-23")), "up to yesterday");
        for bad in [
            "days=5",
            "period=2026-13",
            "period=x",
            "period=2027-01",
            "period=1",
            "from=2026-12-24&to=2026-12-30",
            "from=2026-12-05&to=2026-12-01",
        ] {
            assert_eq!(parse(bad), Range::Days(28), "{bad}");
        }
        for query in ["days=7", "period=2026-11", "period=2025", "period=all", "from=2026-10-05&to=2026-10-09"] {
            assert_eq!(parse(query).query(), query);
        }
    }

    #[test]
    fn compares_ranges() {
        let last = d("2026-12-23");
        let view = |query: &str, last_year: bool| {
            let range = parse(query);
            let (start, end) = range.dates(Some(d("2025-09-08")), last);
            let (from, to) = range.previous(start, end, last_year);
            [start, end, from, to].map(|x| x.to_string())
        };
        assert_eq!(view("days=7", false), ["2026-12-17", "2026-12-23", "2026-12-10", "2026-12-16"]);
        assert_eq!(view("period=2026-11", false), ["2026-11-01", "2026-11-30", "2026-10-01", "2026-10-31"], "whole months");
        assert_eq!(
            view("period=2026-12", false),
            ["2026-12-01", "2026-12-23", "2026-11-01", "2026-11-23"],
            "the same days of the month before"
        );
        assert_eq!(view("period=2026-11", true), ["2026-11-01", "2026-11-30", "2025-11-01", "2025-11-30"]);
        assert_eq!(view("period=2026", false), ["2026-01-01", "2026-12-23", "2025-01-01", "2025-12-23"]);
        assert_eq!(view("from=2026-10-05&to=2026-10-09", false), ["2026-10-05", "2026-10-09", "2026-09-30", "2026-10-04"]);
        assert_eq!(view("period=all", true)[2..], ["2024-05-24", "2025-09-07"], "longer than a year: right before");
        // An unfinished March 30 is held to the end of February.
        assert_eq!(Range::Month(d("2026-03-01")).previous(d("2026-03-01"), d("2026-03-30"), false), (d("2026-02-01"), d("2026-02-28")));
    }

    #[test]
    fn lists_stored_periods() {
        let (months, years) = stored_periods(Some(d("2025-11-20")), d("2026-01-02"));
        assert_eq!(months.iter().map(|m| m["value"].as_str().unwrap()).collect::<Vec<_>>(), ["2026-01", "2025-12", "2025-11"]);
        assert_eq!(years.iter().map(|y| y["label"].as_str().unwrap()).collect::<Vec<_>>(), ["2026년", "2025년"]);
        assert!(stored_periods(None, d("2026-01-02")).0.is_empty());
    }

    #[test]
    fn sums_months() {
        let rows = [(d("2026-10-30"), 1, 2, 3, 4, None), (d("2026-10-31"), 1, 2, 3, 4, Some(0.5)), (d("2026-11-01"), 5, 5, 5, 5, None)];
        assert_eq!(monthly(&rows), [(d("2026-10-30"), 2, 4, 6, 8, Some(0.5)), (d("2026-11-01"), 5, 5, 5, 5, None)]);
    }

    #[test]
    fn draws_bars() {
        let chart = bars(&[("12-01".into(), 0.0), ("12-02".into(), 50.0), ("12-03".into(), 100.0)], "페이지뷰", "");
        let bars = chart["bars"].as_array().unwrap();
        assert_eq!(bars.len(), 3);
        assert_eq!(bars[0]["h"], "0.0");
        assert_eq!(bars[2]["h"], "128.0");
        assert_eq!(bars[2]["w"], "24.0", "width capped");
        assert_eq!(bars[1]["tip"], "12-02 페이지뷰: 50");
        assert_eq!((chart["first"].as_str(), chart["last"].as_str()), (Some("12-01"), Some("12-03")));
        assert!(super::bars(&[], "x", "")["bars"].as_array().unwrap().is_empty());
    }
}
