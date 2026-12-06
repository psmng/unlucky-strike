//! 경제 출생증명서: /projects/birth-economy/ (?d=YYYY-MM-DD shows a report)
//! and one page per year, /projects/birth-economy/<year>/. Data comes from
//! the `lh_*` series that `jobs::history` stores.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::json;
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::birth::{self, History, METRICS, Series};
use crate::routes::reverse;
use crate::util::today_kst;

/// Every history series plus the latest daily won/dollar rate and KOSPI.
async fn load(db: &PgPool) -> anyhow::Result<(History, Option<String>)> {
    let rows: Vec<(String, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT metric, observed_on, value FROM projects_macroobservation WHERE metric = ANY($1) ORDER BY metric, observed_on",
    )
    .bind(METRICS)
    .fetch_all(db)
    .await?;
    let mut map: HashMap<String, Series> = HashMap::new();
    for (metric, date, value) in rows {
        if let Ok(v) = value.to_string().parse::<f64>() {
            map.entry(metric).or_default().push((date, v));
        }
    }
    let latest: Vec<(String, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT DISTINCT ON (metric) metric, observed_on, value FROM projects_macroobservation
         WHERE metric IN ('fx_usd', 'mk_kospi') ORDER BY metric, observed_on DESC",
    )
    .fetch_all(db)
    .await?;
    let pick = |m: &str| latest.iter().find(|r| r.0 == m).and_then(|r| r.2.to_string().parse::<f64>().ok().map(|v| (r.1, v)));
    let fetched: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_macroobservation WHERE metric = ANY($1) HAVING max(fetched_at) IS NOT NULL")
            .bind(METRICS)
            .fetch_optional(db)
            .await?;
    let fetched = fetched.map(|r| (r.0 + Duration::hours(9)).format("%Y-%m-%d %H:%M").to_string());
    Ok((History::from_map(map, pick("fx_usd"), pick("mk_kospi")), fetched))
}

fn year_links(today: NaiveDate) -> Vec<serde_json::Value> {
    birth::years(today)
        .rev()
        .map(|y| json!({"year": y, "url": reverse("birth_economy_year", &[y.to_string()]).unwrap(), "decade": y / 10 * 10}))
        .collect()
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let (history, fetched_at) = load(&app.db).await?;
    // ?d=YYYY-MM-DD, or ?y=&m=&dd= from the jinx day page form (month and
    // day fixed, year typed in).
    let mut raw = req.get("d").unwrap_or("").trim().to_string();
    if raw.is_empty() {
        let num = |k: &str| req.get(k).and_then(|v| v.trim().parse::<u32>().ok());
        if let (Some(y), Some(m), Some(d)) = (num("y"), num("m"), num("dd")) {
            raw = format!("{y:04}-{m:02}-{d:02}");
        }
    }
    let (report, error) = if raw.is_empty() {
        (None, None)
    } else {
        match birth::parse_birth(&raw, today).and_then(|d| birth::report(&history, d, today)) {
            Ok(r) => (Some(r), None),
            Err(e) => (None, Some(e.message())),
        }
    };
    render(
        app,
        &req,
        "birth-economy.html",
        json!({
            "report": report,
            "error": error,
            "input": raw.chars().take(10).collect::<String>(),
            "today": today.to_string(),
            "min_date": format!("{}-01-01", birth::FIRST_YEAR),
            "has_data": history.has_data(),
            "has_key": !app.config.ecos_api_key.is_empty(),
            "fetched_at": fetched_at,
            "years": year_links(today),
            "crises": birth::CRISES.iter().map(|c| json!({"year": c.year, "month": c.month, "title": c.title, "text": c.text})).collect::<Vec<_>>(),
        }),
    )
    .await
}

pub async fn year(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let year: i32 = req.route.param("year").parse().map_err(|_| AppError::NotFound)?;
    if !birth::years(today).contains(&year) {
        return Err(AppError::NotFound);
    }
    let (history, fetched_at) = load(&app.db).await?;
    let report = birth::year_report(&history, year, today);
    let link = |y: i32| {
        birth::years(today).contains(&y).then(|| json!({"year": y, "url": reverse("birth_economy_year", &[y.to_string()]).unwrap()}))
    };
    // A birthday in that year to prefill the form (mid-year, never in the future).
    let sample = NaiveDate::from_ymd_opt(year, 6, 15).unwrap().min(today);
    render(
        app,
        &req,
        "birth-economy-year.html",
        json!({
            "y": report,
            "prev": link(year - 1),
            "next": link(year + 1),
            "years": year_links(today),
            "sample": sample.to_string(),
            "max_date": if year == today.year() { today.to_string() } else { format!("{year}-12-31") },
            "fetched_at": fetched_at,
            "has_key": !app.config.ecos_api_key.is_empty(),
            "current_year": today.year(),
            "month_now": today.month(),
        }),
    )
    .await
}
