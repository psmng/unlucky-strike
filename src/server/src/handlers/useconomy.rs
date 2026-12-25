//! /projects/us-economy/ 미국 경제지표: CPI, PCE, unemployment, payrolls
//! and the Fed's dollar indices, stored by `jobs::us_feeds`
//! (BLS, BEA and Board data, public domain), with the next release dates
//! in Korean time. Also the compact rows shown on the finance hub and the
//! US rates page.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::econ_calendar::{self, day_text, us_release_time};
use crate::freshness;
use crate::fx::{fmt_num, signed};
use crate::handlers::markets::{self, Series};
use crate::handlers::monitor::{on_or_before, pct_change};
use crate::util::today_kst;

const MONTHLY: &[&str] = &["us_cpi", "us_cpi_nsa", "us_core_cpi", "us_core_cpi_nsa", "us_pce", "us_core_pce", "us_unrate", "us_payrolls"];
const DAILY: &[&str] = &["us_dollar_broad", "us_dollar_afe"];
/// Metric whose date tells how current each row of [`key_figures`] is, in its order.
const FIGURE_METRICS: &[&str] = &["us_cpi", "us_core_cpi", "us_pce", "us_core_pce", "us_unrate", "us_payrolls"];

/// (release key, Korean name, metric that the release updates).
pub const RELEASES: &[(&str, &str)] =
    &[("cpi", "소비자물가(CPI)"), ("jobs", "고용보고서(실업률·비농업 고용)"), ("pce", "개인소비지출(PCE) 물가")];

/// Year-over-year percent change of a monthly index at its latest month.
pub fn yoy(series: &Series) -> Option<(NaiveDate, f64)> {
    let (date, last) = *series.last()?;
    let base = series.iter().find(|p| p.0.year() == date.year() - 1 && p.0.month() == date.month())?.1;
    (base > 0.0).then(|| (date, ((last / base - 1.0) * 1000.0).round() / 10.0))
}

/// Year-over-year change at every month that has a value a year before.
pub fn yoy_series(series: &Series) -> Series {
    let by_month: HashMap<(i32, u32), f64> = series.iter().map(|p| ((p.0.year(), p.0.month()), p.1)).collect();
    series
        .iter()
        .filter_map(|(d, v)| {
            let base = by_month.get(&(d.year() - 1, d.month()))?;
            (*base > 0.0).then(|| (*d, ((v / base - 1.0) * 1000.0).round() / 10.0))
        })
        .collect()
}

/// Month-over-month percent change at the latest month.
pub fn mom(series: &Series) -> Option<f64> {
    let n = series.len();
    let (prev, last) = (series.get(n.checked_sub(2)?)?.1, series.get(n - 1)?.1);
    (prev > 0.0).then(|| ((last / prev - 1.0) * 1000.0).round() / 10.0)
}

/// Monthly change of a level series (payrolls in thousands): (date, change).
pub fn diffs(series: &Series) -> Series {
    series.windows(2).map(|w| (w[1].0, w[1].1 - w[0].1)).collect()
}

/// "2026년 11월".
fn month_text(d: NaiveDate) -> String {
    format!("{}년 {}월", d.year(), d.month())
}

/// Korean time of an 8:30 a.m. Eastern release: "12월 10일(수) 밤 10시 30분".
pub fn kst_release(date: NaiveDate) -> String {
    format!("{} {}", day_text(date), us_release_time(date))
}

fn dir(v: f64) -> &'static str {
    if v > 0.0 {
        "up"
    } else if v < 0.0 {
        "down"
    } else {
        "flat"
    }
}

/// Release key -> (next, last) release date.
type Releases = HashMap<String, (Option<NaiveDate>, Option<NaiveDate>)>;

async fn releases(db: &PgPool, today: NaiveDate) -> anyhow::Result<Releases> {
    Ok(around(&econ_calendar::listed_dates(db).await?, today))
}

fn around(listed: &HashMap<String, Vec<NaiveDate>>, today: NaiveDate) -> Releases {
    let mut out = Releases::new();
    // In date order: the first one ahead stays, the last one behind wins.
    for event in econ_calendar::events(listed, today) {
        let Some(key) = event.kind.release() else { continue };
        let (next, last) = out.entry(key.to_string()).or_default();
        if event.date < today {
            *last = Some(event.date);
        } else {
            next.get_or_insert(event.date);
        }
    }
    out
}

async fn load(db: &PgPool, today: NaiveDate) -> anyhow::Result<HashMap<String, Series>> {
    let mut data = markets::load_series(db, MONTHLY, today - Duration::days(365 * 4)).await?;
    data.extend(markets::load_series(db, DAILY, today - Duration::days(400)).await?);
    Ok(data)
}

/// Key figures: (name, value text, unit, sub text, month, change dir).
fn key_figures(data: &HashMap<String, Series>) -> Vec<Value> {
    let mut out = Vec::new();
    let mut push_yoy = |name: &str, nsa: &str, sa: &str, note: &str| {
        let s = &data[nsa];
        match yoy(s) {
            Some((date, v)) => {
                let prev = yoy(&s[..s.len() - 1].to_vec());
                out.push(json!({
                    "name": name, "value": format!("{}%", fmt_num(v, 1)), "month": month_text(date), "note": note,
                    "sub": format!("전월 대비 {}%{}", mom(&data[sa]).map(|m| signed(m, 1)).unwrap_or("-".into()),
                        prev.map(|p| format!(" · 직전 {}%", fmt_num(p.1, 1))).unwrap_or_default()),
                    "dir": prev.map(|p| dir(v - p.1)).unwrap_or("flat"),
                }));
            }
            None => out.push(json!({"name": name, "value": null, "note": note})),
        }
    };
    push_yoy("소비자물가(CPI) 상승률", "us_cpi_nsa", "us_cpi", "전년 동월 대비");
    push_yoy("근원 CPI 상승률", "us_core_cpi_nsa", "us_core_cpi", "식품·에너지 제외");
    push_yoy("PCE 물가 상승률", "us_pce", "us_pce", "연준 목표 2%");
    push_yoy("근원 PCE 상승률", "us_core_pce", "us_core_pce", "연준이 가장 중시");
    let un = &data["us_unrate"];
    match un.last() {
        Some(&(date, v)) => {
            let prev = un.len().checked_sub(2).map(|i| un[i].1);
            out.push(json!({
                "name": "실업률", "value": format!("{}%", fmt_num(v, 1)), "month": month_text(date), "note": "계절조정",
                "sub": prev.map(|p| format!("전월 {}% ({}%p)", fmt_num(p, 1), signed(v - p, 1))).unwrap_or_default(),
                "dir": prev.map(|p| dir(v - p)).unwrap_or("flat"),
            }));
        }
        None => out.push(json!({"name": "실업률", "value": null})),
    }
    let jobs = diffs(&data["us_payrolls"]);
    match jobs.last() {
        Some(&(date, v)) => {
            let avg3: Vec<f64> = jobs.iter().rev().take(3).map(|p| p.1).collect();
            let avg = avg3.iter().sum::<f64>() / avg3.len() as f64;
            out.push(json!({
                "name": "비농업 고용 증감", "value": format!("{}만 명", signed(v / 10.0, 1)), "month": month_text(date), "note": "전월 대비, 계절조정",
                "sub": format!("{}천 명 · 3개월 평균 {}천 명", signed(v, 0), signed(avg, 0)),
                "dir": dir(v),
            }));
        }
        None => out.push(json!({"name": "비농업 고용 증감", "value": null})),
    }
    out
}

fn dollar_rows(data: &HashMap<String, Series>) -> Vec<Value> {
    [("us_dollar_broad", "달러지수 (광의, 26개 통화)"), ("us_dollar_afe", "달러지수 (주요 선진국 통화)")]
        .iter()
        .map(|(m, name)| {
            let s = &data[*m];
            match s.last() {
                Some(&(date, last)) => json!({
                    "name": name, "value": fmt_num(last, 2), "date": date.to_string(),
                    "d1": pct_change(s.len().checked_sub(2).map(|i| s[i].1), last),
                    "m1": pct_change(on_or_before(s, date - Duration::days(30)), last),
                    "y1": pct_change(on_or_before(s, date - Duration::days(365)), last),
                }),
                None => json!({"name": name, "value": null}),
            }
        })
        .collect()
}

fn schedule(rel: &Releases, today: NaiveDate) -> Vec<Value> {
    RELEASES
        .iter()
        .map(|(key, name)| {
            let (next, last) = rel.get(*key).copied().unwrap_or((None, None));
            json!({
                "name": name,
                "next": next.map(kst_release),
                "next_date": next.map(|d| d.to_string()),
                "days": next.map(|d| (d - today).num_days()),
                "last": last.map(|d| d.to_string()),
            })
        })
        .collect()
}

/// Next release of each US indicator, soonest first, for the home schedule.
pub async fn upcoming_releases(db: &PgPool, today: NaiveDate) -> anyhow::Result<Vec<Value>> {
    let rel = releases(db, today).await?;
    let mut rows: Vec<Value> = schedule(&rel, today).into_iter().filter(|r| !r["next"].is_null()).collect();
    rows.sort_by_key(|r| r["next_date"].as_str().map(String::from));
    Ok(rows)
}

/// Compact rows for the finance hub and the US rates page.
pub async fn compact(db: &PgPool, today: NaiveDate) -> anyhow::Result<Value> {
    let data = load(db, today).await?;
    let mut figures = key_figures(&data);
    let late = |m: &str| data[m].last().is_some_and(|p| freshness::is_late(m, p.0, today));
    for (figure, metric) in figures.iter_mut().zip(FIGURE_METRICS) {
        figure["late"] = json!(late(metric));
    }
    let mut dollar = dollar_rows(&data);
    for (row, metric) in dollar.iter_mut().zip(DAILY) {
        row["late"] = json!(late(metric));
    }
    if figures.iter().all(|f| f["value"].is_null()) && data["us_dollar_broad"].is_empty() {
        return Ok(Value::Null);
    }
    let rel = releases(db, today).await?;
    let next = schedule(&rel, today).into_iter().filter(|r| !r["next"].is_null()).min_by_key(|r| r["next_date"].as_str().map(String::from));
    Ok(json!({"figures": figures, "dollar": dollar, "next": next}))
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let data = load(&app.db, today).await?;
    let figures = key_figures(&data);
    let rel = releases(&app.db, today).await?;
    let has_data = figures.iter().any(|f| !f["value"].is_null());

    // Last 13 months side by side.
    let cpi = yoy_series(&data["us_cpi_nsa"]);
    let core = yoy_series(&data["us_core_cpi_nsa"]);
    let pce = yoy_series(&data["us_core_pce"]);
    let jobs = diffs(&data["us_payrolls"]);
    let at = |s: &Series, d: NaiveDate| s.iter().find(|p| p.0 == d).map(|p| p.1);
    let months: Vec<NaiveDate> = data["us_unrate"].iter().chain(data["us_cpi_nsa"].iter()).map(|p| p.0).collect();
    let mut months: Vec<NaiveDate> = months.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().rev().take(13).collect();
    months.sort_unstable_by(|a, b| b.cmp(a));
    let table: Vec<Value> = months
        .iter()
        .map(|d| {
            json!({
                "month": d.format("%Y.%m").to_string(),
                "cpi": at(&cpi, *d).map(|v| fmt_num(v, 1)),
                "core": at(&core, *d).map(|v| fmt_num(v, 1)),
                "pce": at(&pce, *d).map(|v| fmt_num(v, 1)),
                "unrate": at(&data["us_unrate"], *d).map(|v| fmt_num(v, 1)),
                "jobs": at(&jobs, *d).map(|v| signed(v, 0)),
            })
        })
        .collect();
    let since = |s: &Series, days: i64| -> Series { s.iter().filter(|p| p.0 > today - Duration::days(days)).copied().collect() };
    let inflation_chart = crate::handlers::rates::chart(
        &["CPI", "근원 CPI", "근원 PCE"],
        &[&since(&cpi, 365 * 3), &since(&core, 365 * 3), &since(&pce, 365 * 3)],
        "최근 3년, 전년 동월 대비 %",
    );
    let dollar_chart = crate::handlers::rates::chart(
        &["광의", "주요 선진국 통화"],
        &[&since(&data["us_dollar_broad"], 365), &since(&data["us_dollar_afe"], 365)],
        "최근 1년, 2006년 1월 = 100",
    );
    let cpi_now = figures[0]["value"].as_str().map(String::from);
    let core_now = figures[1]["value"].as_str().map(String::from);
    let un_now = figures[4]["value"].as_str().map(String::from);
    let cpi_month = figures[0]["month"].as_str().map(String::from);
    let next_cpi = rel.get("cpi").and_then(|r| r.0).map(kst_release);
    let fetched: Option<(chrono::DateTime<chrono::Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_macroobservation WHERE metric = ANY($1) HAVING max(fetched_at) IS NOT NULL")
            .bind(MONTHLY.iter().chain(DAILY).copied().collect::<Vec<&str>>())
            .fetch_optional(&app.db)
            .await?;
    render(
        app,
        &req,
        "us-economy.html",
        json!({
            "figures": figures,
            "dollar": dollar_rows(&data),
            "schedule": schedule(&rel, today),
            "table": table,
            "inflation_chart": inflation_chart,
            "dollar_chart": dollar_chart,
            "cpi_now": cpi_now,
            "core_now": core_now,
            "un_now": un_now,
            "cpi_month": cpi_month,
            "next_cpi": next_cpi,
            "has_data": has_data,
            "fetched_at": fetched.map(|(t,)| t.with_timezone(&*crate::util::KST).format("%Y-%m-%d %H:%M").to_string()),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, 1).unwrap()
    }

    #[test]
    fn inflation_and_jobs_math() {
        let s: Series = vec![(d(2025, 10), 320.0), (d(2025, 11), 321.0), (d(2026, 10), 328.0), (d(2026, 11), 329.5)];
        assert_eq!(yoy(&s), Some((d(2026, 11), 2.6)));
        assert_eq!(yoy_series(&s), vec![(d(2026, 10), 2.5), (d(2026, 11), 2.6)]);
        assert_eq!(mom(&s), Some(0.5));
        assert_eq!(yoy(&vec![(d(2026, 11), 1.0)]), None);
        let p: Series = vec![(d(2026, 9), 159000.0), (d(2026, 10), 159150.0), (d(2026, 11), 159100.0)];
        assert_eq!(diffs(&p), vec![(d(2026, 10), 150.0), (d(2026, 11), -50.0)]);
        assert_eq!(signed(-50.0, 0), "-50");
        assert_eq!(signed(0.0, 1), "0.0");
    }

    #[test]
    fn release_times_in_korea() {
        let day = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        assert_eq!(kst_release(day(2026, 12, 10)), "12월 10일(목) 밤 10시 30분");
        assert_eq!(kst_release(day(2026, 7, 15)), "7월 15일(수) 밤 9시 30분");
    }

    #[test]
    fn next_and_last_release() {
        let day = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let rows = schedule(&around(&HashMap::new(), day(2026, 12, 11)), day(2026, 12, 11));
        assert_eq!((rows[0]["next"].as_str(), rows[0]["last"].as_str()), (Some("1월 13일(수) 밤 10시 30분"), Some("2026-12-10")));
        assert_eq!(rows[0]["days"], 33);
        // BEA moved the PCE report by a day.
        let listed = HashMap::from([("pce".to_string(), vec![day(2026, 12, 23), day(2027, 1, 29)])]);
        let rows = schedule(&around(&listed, day(2026, 12, 25)), day(2026, 12, 25));
        assert_eq!((rows[2]["next_date"].as_str(), rows[2]["last"].as_str()), (Some("2027-01-29"), Some("2026-12-23")));
    }
}
