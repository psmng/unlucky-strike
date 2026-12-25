//! sync_econ_results: what each past event of the finance calendar brought,
//! from 한국은행 ECOS (base rate, GDP), BLS (CPI, jobs), BEA (PCE) and the
//! Federal Reserve Board (FOMC), into `projects_econ_result`.
//!
//! Runs shortly after the usual release hours. It asks a source only while an
//! event that has passed has no outcome, so most runs make no request. A
//! figure that is not out yet is no failure: the next run asks again.

use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, Utc};
use rust_decimal::prelude::ToPrimitive;
use serde_json::{Map, Value};
use sqlx::PgPool;

use super::agencies::{self, SeriesPoints};
use super::get_json;
use super::macro_data::{Point, parse_ecos};
use crate::econ_calendar::{self, Event, Kind};
use crate::econ_results::{self, Outcome, Results};

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";
/// ECOS 200Y102 (주요지표, 분기): real GDP growth against the quarter before
/// (seasonally adjusted) and against the year before.
const GDP_QOQ: &str = "10111";
const GDP_YOY: &str = "10211";

/// An event without an outcome after this long is given up on.
const GIVE_UP_DAYS: i64 = 60;
/// Second GDP estimates replace the first ones in place, on a day ECOS does
/// not tell. For this long the stored outcome follows ECOS.
const GDP_SETTLE_DAYS: i64 = 7;

pub struct Keys<'a> {
    pub ecos: &'a str,
    pub bea: &'a str,
}

/// Whether `event` needs a look now.
pub fn is_due(event: &Event, stored: bool, now: DateTime<Utc>) -> bool {
    let today = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
    let age = (today - event.date).num_days();
    if event.released_at() > now || age > GIVE_UP_DAYS {
        return false;
    }
    match event.kind {
        // On the day itself ECOS may still show the first estimate.
        Kind::Gdp if event.period.ends_with("-2") => age >= 1 && (!stored || age <= GDP_SETTLE_DAYS),
        // Later the second estimate would pass for the first.
        Kind::Gdp => !stored && age <= GIVE_UP_DAYS / 2,
        _ => !stored,
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn value_at(points: &[Point], day: NaiveDate) -> Option<f64> {
    points.iter().find(|p| p.observed_on == day)?.value.to_f64()
}

/// Percent change over `months` up to `month`, one decimal as published.
fn change(points: &[Point], month: NaiveDate, months: u32) -> Option<f64> {
    let (now, base) = (value_at(points, month)?, value_at(points, month - Months::new(months))?);
    (base > 0.0).then(|| round1((now / base - 1.0) * 100.0))
}

fn series<'a>(data: &'a SeriesPoints, id: &str) -> &'a [Point] {
    data.get(id).map(Vec::as_slice).unwrap_or_default()
}

/// Year over year from `[index, core]` in `yearly`, month over month from
/// `monthly`. None while any index lacks `month`.
fn prices(data: &SeriesPoints, yearly: [&str; 2], monthly: [&str; 2], month: NaiveDate) -> Option<Outcome> {
    let ([all, core], [all_sa, core_sa]) = (yearly.map(|id| series(data, id)), monthly.map(|id| series(data, id)));
    if [all, core, all_sa, core_sa].iter().any(|s| value_at(s, month).is_none()) {
        return None;
    }
    let before = month - Months::new(1);
    Some(Outcome::Prices {
        yoy: change(all, month, 12),
        yoy_prev: change(all, before, 12),
        mom: change(all_sa, month, 1),
        core_yoy: change(core, month, 12),
        core_yoy_prev: change(core, before, 12),
        core_mom: change(core_sa, month, 1),
    })
}

/// BLS publishes the CPI's yearly change from the unadjusted index and the
/// monthly one from the adjusted index.
pub fn cpi(data: &SeriesPoints, month: NaiveDate) -> Option<Outcome> {
    prices(data, [agencies::CPI_NSA, agencies::CORE_CPI_NSA], [agencies::CPI, agencies::CORE_CPI], month)
}

pub fn pce(data: &SeriesPoints, month: NaiveDate) -> Option<Outcome> {
    prices(data, [agencies::PCE, agencies::CORE_PCE], [agencies::PCE, agencies::CORE_PCE], month)
}

pub fn jobs(data: &SeriesPoints, month: NaiveDate) -> Option<Outcome> {
    let (unrate, payrolls) = (series(data, agencies::UNRATE), series(data, agencies::PAYROLLS));
    let before = month - Months::new(1);
    let added = |m: NaiveDate| Some(value_at(payrolls, m)? - value_at(payrolls, m - Months::new(1))?);
    value_at(payrolls, month)?;
    Some(Outcome::Jobs {
        unrate: value_at(unrate, month)?,
        unrate_prev: value_at(unrate, before),
        payrolls: added(month),
        payrolls_prev: added(before),
    })
}

/// The base rate on the day of the decision. ECOS adds each day's value a
/// business day or so later, so a value for that day is the decided one.
pub fn base_rate(points: &[Point], day: NaiveDate) -> Option<Outcome> {
    let prev = points.iter().filter(|p| p.observed_on < day).max_by_key(|p| p.observed_on)?;
    Some(Outcome::Bok { rate: value_at(points, day)?, prev: prev.value.to_f64()? })
}

/// Quarterly ECOS rows of `item`: ("2026Q3", 1.1).
fn quarters(payload: &Map<String, Value>, item: &str) -> Vec<(String, f64)> {
    let rows = payload.get("StatisticSearch").and_then(|s| s.get("row")).and_then(Value::as_array);
    let get = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).map(|s| s.trim().to_string());
    rows.into_iter()
        .flatten()
        .filter(|row| get(row, "ITEM_CODE1").as_deref() == Some(item))
        .filter_map(|row| Some((get(row, "TIME")?, get(row, "DATA_VALUE")?.parse().ok()?)))
        .collect()
}

fn quarter_before(quarter: &str) -> Option<String> {
    let (year, q) = quarter.split_once('Q')?;
    let (year, q): (i32, u32) = (year.parse().ok()?, q.parse().ok()?);
    Some(if q == 1 { format!("{}Q4", year - 1) } else { format!("{year}Q{}", q - 1) })
}

/// `first`: the first estimate of the same quarter, for a second one.
pub fn gdp(qoq: &[(String, f64)], yoy: &[(String, f64)], quarter: &str, first: Option<f64>) -> Option<Outcome> {
    let at = |rows: &[(String, f64)], q: &str| rows.iter().find(|r| r.0 == q).map(|r| r.1);
    Some(Outcome::Gdp { qoq: at(qoq, quarter)?, yoy: at(yoy, quarter), qoq_prev: quarter_before(quarter).and_then(|q| at(qoq, &q)), first })
}

async fn ecos(http: &reqwest::Client, key: &str, path: &str) -> Result<Map<String, Value>, String> {
    if key.is_empty() {
        return Err("ECOS_API_KEY is not configured.".into());
    }
    let payload = get_json(http, &format!("{ECOS_API_URL}/{key}/json/kr/1/100/{path}"), &[], "ECOS").await?;
    // Reads the answer's status: an error here is a refused request.
    match payload.get("RESULT").and_then(|r| r.get("CODE")).and_then(Value::as_str) {
        None | Some("INFO-200") => Ok(payload),
        Some(_) => Err(parse_ecos(&payload).err().unwrap_or_else(|| "ECOS refused the request.".into())),
    }
}

/// SeriesPoints series are fetched once per kind; `cache` keeps them for the run.
async fn us_outcome(
    http: &reqwest::Client,
    keys: &Keys<'_>,
    event: &Event,
    cache: &mut std::collections::HashMap<Kind, SeriesPoints>,
) -> Result<Option<Outcome>, String> {
    let month = NaiveDate::parse_from_str(&format!("{}-01", event.period), "%Y-%m-%d").map_err(|_| "Invalid period.")?;
    let (from, to) = (month.year() - 2, month.year());
    if !cache.contains_key(&event.kind) {
        let data = match event.kind {
            Kind::Cpi => {
                agencies::bls(http, &[agencies::CPI, agencies::CPI_NSA, agencies::CORE_CPI, agencies::CORE_CPI_NSA], from, to).await?
            }
            Kind::Jobs => agencies::bls(http, &[agencies::UNRATE, agencies::PAYROLLS], from, to).await?,
            _ => agencies::bea_pce(http, keys.bea, from..=to).await?,
        };
        cache.insert(event.kind, data);
    }
    let data = &cache[&event.kind];
    Ok(match event.kind {
        Kind::Cpi => cpi(data, month),
        Kind::Jobs => jobs(data, month),
        _ => pce(data, month),
    })
}

async fn korean_outcome(http: &reqwest::Client, keys: &Keys<'_>, event: &Event, stored: &Results) -> Result<Option<Outcome>, String> {
    if event.kind == Kind::Bok {
        let (from, to) = (event.date - Duration::days(14), event.date);
        let path = format!("722Y001/D/{}/{}/0101000", from.format("%Y%m%d"), to.format("%Y%m%d"));
        return Ok(base_rate(&parse_ecos(&ecos(http, keys.ecos, &path).await?)?, event.date));
    }
    let Some((quarter, estimate)) = event.period.split_once('-') else { return Err("Invalid period.".into()) };
    let from = quarter_before(quarter).ok_or("Invalid period.")?;
    let qoq = quarters(&ecos(http, keys.ecos, &format!("200Y102/Q/{from}/{quarter}/{GDP_QOQ}")).await?, GDP_QOQ);
    let yoy = quarters(&ecos(http, keys.ecos, &format!("200Y102/Q/{from}/{quarter}/{GDP_YOY}")).await?, GDP_YOY);
    let first = match stored.get(&(Kind::Gdp.key().to_string(), format!("{quarter}-1"))) {
        Some(Outcome::Gdp { qoq, .. }) if estimate == "2" => Some(*qoq),
        _ => None,
    };
    Ok(gdp(&qoq, &yoy, quarter, first))
}

async fn save(db: &PgPool, event: &Event, outcome: &Outcome) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO projects_econ_result (kind, period, event_date, outcome) VALUES ($1, $2, $3, $4::jsonb)
         ON CONFLICT (kind, period) DO UPDATE SET event_date = EXCLUDED.event_date, outcome = EXCLUDED.outcome, fetched_at = now()
         WHERE projects_econ_result.outcome IS DISTINCT FROM EXCLUDED.outcome",
    )
    .bind(event.kind.key())
    .bind(&event.period)
    .bind(event.date)
    .bind(serde_json::to_string(outcome)?)
    .execute(db)
    .await?;
    if let (Outcome::Fomc { lower, upper, .. }, Ok(day)) = (outcome, event.period.parse::<NaiveDate>()) {
        save_target_range(db, day + Duration::days(1), *lower, *upper).await?;
    }
    Ok(())
}

/// The new target range from its first day (the day after the meeting), for
/// the US rates page: the New York Fed publishes that day's row a business day
/// later, and then replaces this one.
async fn save_target_range(db: &PgPool, day: NaiveDate, lower: f64, upper: f64) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at, source)
         SELECT m, $1, v::numeric, now(), 'frb' FROM UNNEST($2::text[], $3::float8[]) AS t(m, v)
         ON CONFLICT (metric, observed_on) DO NOTHING",
    )
    .bind(day)
    .bind(["us_fed_lower", "us_fed_upper"].as_slice())
    .bind([lower, upper].as_slice())
    .execute(db)
    .await?;
    Ok(())
}

/// Saves what is out and fails at the end if any source failed.
pub async fn sync(db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>, now: DateTime<Utc>) -> anyhow::Result<()> {
    let today = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
    let mut stored = econ_results::load(db).await?;
    let events = econ_calendar::events(&econ_calendar::listed_dates(db).await?, today);
    let (mut saved, mut waiting, mut failures) = (0, Vec::new(), Vec::<String>::new());
    let mut cache = std::collections::HashMap::new();
    let due: Vec<&Event> = events.iter().filter(|e| is_due(e, econ_results::of(&stored, e).is_some(), now)).collect();
    for event in due {
        let outcome = match event.kind {
            Kind::Bok | Kind::Gdp => korean_outcome(http, keys, event, &stored).await,
            Kind::Fomc => match event.period.parse() {
                Ok(day) => agencies::fomc_decision(http, day)
                    .await
                    .map(|d| d.map(|d| Outcome::Fomc { lower: d.lower, upper: d.upper, change: d.change })),
                Err(_) => Err("Invalid period.".into()),
            },
            Kind::Cpi | Kind::Jobs | Kind::Pce => us_outcome(http, keys, event, &mut cache).await,
        };
        match outcome {
            Ok(Some(outcome)) => {
                save(db, event, &outcome).await?;
                stored.insert((event.kind.key().to_string(), event.period.clone()), outcome);
                saved += 1;
            }
            Ok(None) => waiting.push(format!("{} {}", event.kind.key(), event.period)),
            Err(e) => failures.push(format!("{} {}: {e}", event.kind.key(), event.period)),
        }
    }
    println!("Saved {saved} event outcome(s); not out yet: {}.", if waiting.is_empty() { "none".into() } else { waiting.join(", ") });
    if !failures.is_empty() {
        anyhow::bail!("Event outcomes failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn points(rows: &[(NaiveDate, &str)]) -> Vec<Point> {
        rows.iter().map(|(observed_on, v)| Point { observed_on: *observed_on, value: v.parse().unwrap() }).collect()
    }

    fn event(kind: Kind, period: &str) -> Event {
        let all = econ_calendar::events(&HashMap::new(), d(2027, 1, 1));
        all.into_iter().find(|e| e.kind == kind && e.period == period).unwrap_or_else(|| panic!("{period}"))
    }

    #[test]
    fn asks_only_after_the_release() {
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        // January 8, 8:30 a.m. in Washington is 22:30 in Korea.
        let jobs = event(Kind::Jobs, "2026-12");
        assert!(!is_due(&jobs, false, at("2027-01-08T22:29:00+09:00")) && is_due(&jobs, false, at("2027-01-08T22:30:00+09:00")));
        assert!(!is_due(&jobs, true, at("2027-01-08T23:00:00+09:00")), "already stored");
        assert!(is_due(&jobs, false, at("2027-03-09T03:00:00+09:00")) && !is_due(&jobs, false, at("2027-03-10T03:00:00+09:00")));
        // 21:30 in summer; the FOMC at 4 a.m., 3 a.m. in summer.
        assert!(is_due(&event(Kind::Cpi, "2027-05"), false, at("2027-06-10T21:30:00+09:00")));
        assert!(!is_due(&event(Kind::Fomc, "2027-01-27"), false, at("2027-01-28T03:59:00+09:00")));
        assert!(is_due(&event(Kind::Fomc, "2027-01-27"), false, at("2027-01-28T04:00:00+09:00")));
        assert!(is_due(&event(Kind::Fomc, "2027-03-17"), false, at("2027-03-18T03:00:00+09:00")));
        // First GDP estimate at once; the second from the next day, then for a week.
        assert!(is_due(&event(Kind::Gdp, "2026Q4-1"), false, at("2027-01-21T09:00:00+09:00")));
        assert!(!is_due(&event(Kind::Gdp, "2026Q4-1"), false, at("2027-03-10T09:00:00+09:00")), "the second estimate is out");
        let second = event(Kind::Gdp, "2026Q4-2");
        assert!(!is_due(&second, false, at("2027-03-10T16:00:00+09:00")));
        assert!(is_due(&second, true, at("2027-03-12T09:00:00+09:00")) && !is_due(&second, true, at("2027-03-18T09:00:00+09:00")));
    }

    #[test]
    fn cpi_as_bls_headlines_it() {
        let month = d(2026, 11, 1);
        let nsa = points(&[(d(2025, 11, 1), "324.122"), (d(2026, 10, 1), "337.511"), (month, "336.040")]);
        let sa = points(&[(d(2026, 10, 1), "337.476"), (month, "337.196")]);
        let core_nsa = points(&[(d(2025, 11, 1), "330.5"), (month, "339.968")]);
        let mut data: SeriesPoints =
            [(agencies::CPI_NSA.to_string(), nsa), (agencies::CPI.to_string(), sa), (agencies::CORE_CPI_NSA.to_string(), core_nsa)].into();
        assert_eq!(cpi(&data, month), None, "one index is still missing");
        data.insert(agencies::CORE_CPI.into(), points(&[(d(2026, 10, 1), "339.900"), (month, "340.732")]));
        let want = Outcome::Prices {
            yoy: Some(3.7),
            yoy_prev: None, // October 2025 was never published.
            mom: Some(-0.1),
            core_yoy: Some(2.9),
            core_yoy_prev: None,
            core_mom: Some(0.2),
        };
        assert_eq!(cpi(&data, month), Some(want));
        assert_eq!(cpi(&data, d(2026, 12, 1)), None);
    }

    #[test]
    fn jobs_with_the_month_before_as_revised() {
        let payrolls = points(&[(d(2026, 9, 1), "159071"), (d(2026, 10, 1), "159215"), (d(2026, 11, 1), "159209")]);
        let unrate = points(&[(d(2026, 10, 1), "4.1"), (d(2026, 11, 1), "4.0")]);
        let data: SeriesPoints = [(agencies::PAYROLLS.to_string(), payrolls), (agencies::UNRATE.to_string(), unrate)].into();
        let want = Outcome::Jobs { unrate: 4.0, unrate_prev: Some(4.1), payrolls: Some(-6.0), payrolls_prev: Some(144.0) };
        assert_eq!(jobs(&data, d(2026, 11, 1)), Some(want));
        assert_eq!(jobs(&data, d(2026, 12, 1)), None);
    }

    #[test]
    fn base_rate_waits_for_the_day_itself() {
        let day = d(2026, 11, 26);
        let mut rows = vec![(d(2026, 11, 24), "3"), (d(2026, 11, 25), "3")];
        assert_eq!(base_rate(&points(&rows), day), None);
        rows.push((day, "3.25"));
        assert_eq!(base_rate(&points(&rows), day), Some(Outcome::Bok { rate: 3.25, prev: 3.0 }));
    }

    #[test]
    fn reads_quarterly_gdp() {
        let row = |item: &str, time: &str, value: &str| json!({"STAT_CODE": "200Y102", "ITEM_CODE1": item, "UNIT_NAME": "%", "TIME": time, "DATA_VALUE": value});
        let payload =
            json!({"StatisticSearch": {"list_total_count": 2, "row": [row(GDP_QOQ, "2026Q2", "0.6"), row(GDP_QOQ, "2026Q3", "1.1")]}});
        let qoq = quarters(payload.as_object().unwrap(), GDP_QOQ);
        let yoy = vec![("2026Q3".to_string(), 3.9)];
        let want = Outcome::Gdp { qoq: 1.1, yoy: Some(3.9), qoq_prev: Some(0.6), first: Some(1.0) };
        assert_eq!(gdp(&qoq, &yoy, "2026Q3", Some(1.0)), Some(want));
        assert_eq!(gdp(&qoq, &yoy, "2026Q4", None), None);
        assert_eq!(quarter_before("2027Q1").as_deref(), Some("2026Q4"));
    }
}
