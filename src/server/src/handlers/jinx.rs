//! 징크스 연구소: /projects/jinx-lab/ (verdict board, today's date, luckiest
//! and unluckiest days), /projects/jinx-lab/<jinx>/ and one page per calendar
//! day, /projects/jinx-lab/day/<MM-DD>/. Data from `jobs::history`.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::json;
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, redirect, render};
use crate::jinx::{self, DAILY_METRIC, Data, YEARLY_METRIC};
use crate::routes::reverse;
use crate::util::today_kst;

/// The KOSPI history behind every 징크스 page (thousands of daily closes),
/// read once every 10 minutes instead of on each view; it changes daily.
static DATA: crate::util::TtlCache<(), (Data, Option<String>)> = crate::util::TtlCache::new(std::time::Duration::from_secs(600));

async fn load(db: &PgPool) -> anyhow::Result<std::sync::Arc<(Data, Option<String>)>> {
    DATA.get_or_load((), || load_fresh(db)).await
}

async fn load_fresh(db: &PgPool) -> anyhow::Result<(Data, Option<String>)> {
    let rows: Vec<(String, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT metric, observed_on, value FROM projects_macroobservation WHERE metric = ANY($1) ORDER BY metric, observed_on",
    )
    .bind([DAILY_METRIC, YEARLY_METRIC])
    .fetch_all(db)
    .await?;
    let mut map: HashMap<String, jinx::Series> = HashMap::new();
    for (metric, date, value) in rows {
        if let Ok(v) = value.to_string().parse::<f64>() {
            map.entry(metric).or_default().push((date, v));
        }
    }
    let fetched: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_macroobservation WHERE metric = $1 HAVING max(fetched_at) IS NOT NULL")
            .bind(DAILY_METRIC)
            .fetch_optional(db)
            .await?;
    let fetched = fetched.map(|r| (r.0 + Duration::hours(9)).format("%Y-%m-%d %H:%M").to_string());
    Ok((Data::new(map.remove(DAILY_METRIC).unwrap_or_default(), map.remove(YEARLY_METRIC).unwrap_or_default()), fetched))
}

fn day_url(slug: &str) -> String {
    reverse("jinx_day", &[slug.to_string()]).unwrap()
}

fn common(data: &Data, fetched_at: Option<String>, app: &Shared) -> serde_json::Value {
    json!({
        "has_data": data.has_data(),
        "has_key": !app.config.ecos_api_key.is_empty(),
        "fetched_at": fetched_at,
        "first_year": data.first_year(),
        "last_date": data.last_date().map(|d| d.to_string()),
        "jinx_links": jinx::JINXES.iter().map(|j| json!({"slug": j.slug, "title": j.title, "url": reverse("jinx_detail", &[j.slug.to_string()]).unwrap()})).collect::<Vec<_>>(),
        "months": (1..=12).collect::<Vec<u32>>(),
        "days": (1..=31).collect::<Vec<u32>>(),
    })
}

fn merge(mut a: serde_json::Value, b: serde_json::Value) -> serde_json::Value {
    if let (Some(a), serde_json::Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    // The date form: ?m=12&d=6 goes to that day's page.
    if let (Some(m), Some(d)) = (req.get("m"), req.get("d")) {
        let slug = format!("{:0>2}-{:0>2}", m.trim(), d.trim());
        if jinx::parse_day(&slug).is_some() {
            return Ok(redirect(&day_url(&slug), false));
        }
    }
    let today = today_kst();
    let loaded = load(&app.db).await?;
    let (data, fetched_at) = (&loaded.0, loaded.1.clone());
    let results = jinx::evaluate_all(data, today);
    let ranking = jinx::day_ranking(data);
    let todays = jinx::day_report(data, &ranking, today.month(), today.day());
    let pick = |r: &jinx::DayRank| json!({"label": r.label, "url": day_url(&r.slug), "mean": r.stat.mean_text, "up": r.stat.up_text, "n": r.stat.n});
    let counts = ["fact", "lean", "myth", "reverse", "unknown"].map(|k| results.iter().filter(|r| r.verdict.key == k).count());
    render(
        app,
        &req,
        "jinx-lab.html",
        merge(
            common(data, fetched_at, app),
            json!({
                "results": results.iter().map(|r| merge(json!(r), json!({"url": reverse("jinx_detail", &[r.slug.to_string()]).unwrap()}))).collect::<Vec<_>>(),
                "counts": {"fact": counts[0], "lean": counts[1], "myth": counts[2], "reverse": counts[3], "unknown": counts[4]},
                "today": merge(json!(todays), json!({"url": day_url(&todays.slug)})),
                "lucky": ranking.iter().take(5).map(pick).collect::<Vec<_>>(),
                "unlucky": ranking.iter().rev().take(5).map(pick).collect::<Vec<_>>(),
                "f13": results.iter().find(|r| r.slug == "friday-13th"),
                "today_month": today.month(),
                "today_day": today.day(),
            }),
        ),
    )
    .await
}

pub async fn detail(app: &Shared, req: Req) -> HandlerResult {
    let j = jinx::jinx(req.route.param("jinx")).ok_or(AppError::NotFound)?;
    let today = today_kst();
    let loaded = load(&app.db).await?;
    let (data, fetched_at) = (&loaded.0, loaded.1.clone());
    let result = jinx::evaluate(j, data, today);
    let others: Vec<_> = jinx::evaluate_all(data, today)
        .into_iter()
        .filter(|r| r.slug != j.slug)
        .map(|r| json!({"title": r.title, "verdict": r.verdict, "url": reverse("jinx_detail", &[r.slug.to_string()]).unwrap()}))
        .collect();
    render(app, &req, "jinx-detail.html", merge(common(data, fetched_at, app), json!({"r": result, "others": others}))).await
}

pub async fn day(app: &Shared, req: Req) -> HandlerResult {
    let (m, d) = jinx::parse_day(req.route.param("day")).ok_or(AppError::NotFound)?;
    let loaded = load(&app.db).await?;
    let (data, fetched_at) = (&loaded.0, loaded.1.clone());
    let ranking = jinx::day_ranking(data);
    let report = jinx::day_report(data, &ranking, m, d);
    let month_days: Vec<_> = jinx::all_days()
        .into_iter()
        .filter(|(mm, _)| *mm == m)
        .map(|(mm, dd)| json!({"day": dd, "url": day_url(&jinx::day_slug(mm, dd)), "current": dd == d}))
        .collect();
    render(
        app,
        &req,
        "jinx-day.html",
        merge(
            common(data, fetched_at, app),
            json!({
                "r": report,
                "prev_url": day_url(&report.prev),
                "next_url": day_url(&report.next),
                "month_days": month_days,
                "current_year": crate::util::today_kst().year(),
                "tag_links": report.tags.iter().map(|(s, t)| json!({"title": t, "url": reverse("jinx_detail", &[s.to_string()]).unwrap()})).collect::<Vec<_>>(),
            }),
        ),
    )
    .await
}
