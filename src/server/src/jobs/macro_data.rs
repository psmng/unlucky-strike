//! Daily job: won/dollar (the rows of `jobs::fx`), base rate (ECOS), oil and
//! gas (EIA) and Discord threshold alerts on them (port of projects/macro_*.py and sync_macro_data).

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::us_feeds::{self, Feed};
use super::{fx, get_json};

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";
const OBSERVATION_LOOKBACK_DAYS: i64 = 30;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// ECOS (stat_code, cycle, item_code)
    Ecos(&'static str, &'static str, &'static str),
    Us(Feed),
    /// Rates of 한국수출입은행 that `jobs::fx` stores under this metric.
    Fx(&'static str),
}

pub struct MacroMetric {
    pub code: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub provider: &'static str,
    pub source_url: &'static str,
    pub origin: Origin,
}

pub static MACRO_METRICS: &[MacroMetric] = &[
    MacroMetric {
        code: "usd_krw",
        name: "원/달러 환율",
        unit: "원/USD",
        provider: "한국수출입은행",
        source_url: "https://www.koreaexim.go.kr/",
        origin: Origin::Fx("fx_usd"),
    },
    MacroMetric {
        code: "bok_base_rate",
        name: "한국은행 기준금리",
        unit: "연 %",
        provider: "ECOS",
        source_url: "https://ecos.bok.or.kr/",
        origin: Origin::Ecos("722Y001", "D", "0101000"),
    },
    MacroMetric {
        code: "wti_oil",
        name: "WTI 원유",
        unit: "USD/배럴",
        provider: "EIA",
        source_url: "https://www.eia.gov/dnav/pet/pet_pri_spt_s1_d.htm",
        origin: Origin::Us(Feed::Oil),
    },
    MacroMetric {
        code: "brent_oil",
        name: "Brent 원유",
        unit: "USD/배럴",
        provider: "EIA",
        source_url: "https://www.eia.gov/dnav/pet/pet_pri_spt_s1_d.htm",
        origin: Origin::Us(Feed::Oil),
    },
    MacroMetric {
        code: "henry_hub_gas",
        name: "Henry Hub 천연가스",
        unit: "USD/MMBtu",
        provider: "EIA",
        source_url: "https://www.eia.gov/dnav/ng/hist/rngwhhdD.htm",
        origin: Origin::Us(Feed::Gas),
    },
];

pub fn metric(code: &str) -> Option<&'static MacroMetric> {
    MACRO_METRICS.iter().find(|m| m.code == code)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub observed_on: NaiveDate,
    pub value: Decimal,
}

type R<T> = Result<T, String>;

fn parse_decimal(value: Option<&Value>, source: &str) -> R<Decimal> {
    let s = value.and_then(|v| v.as_str()).ok_or_else(|| format!("{source} returned an invalid observation value."))?;
    s.trim()
        .parse::<Decimal>()
        .or_else(|_| Decimal::from_scientific(s.trim()))
        .map_err(|_| format!("{source} returned an invalid observation value."))
}

fn parse_date(value: Option<&Value>, fmt: &str, source: &str) -> R<NaiveDate> {
    let s = value.and_then(|v| v.as_str()).ok_or_else(|| format!("{source} returned an invalid observation date."))?;
    NaiveDate::parse_from_str(s, fmt).map_err(|_| format!("{source} returned an invalid observation date."))
}

pub fn parse_ecos(payload: &serde_json::Map<String, Value>) -> R<Vec<Point>> {
    let Some(response) = payload.get("StatisticSearch") else {
        let code = payload.get("RESULT").and_then(|r| r.get("CODE")).and_then(|c| c.as_str());
        if code == Some("INFO-200") {
            return Ok(Vec::new());
        }
        let safe = code.filter(|c| !c.is_empty() && c.chars().all(char::is_alphanumeric)).unwrap_or("unknown");
        return Err(format!("ECOS returned status {safe}."));
    };
    let rows = response.get("row").and_then(|r| r.as_array()).ok_or("ECOS returned an invalid observation list.")?;
    rows.iter()
        .map(|row| {
            if !row.is_object() {
                return Err("ECOS returned an invalid observation.".to_string());
            }
            Ok(Point { observed_on: parse_date(row.get("TIME"), "%Y%m%d", "ECOS")?, value: parse_decimal(row.get("DATA_VALUE"), "ECOS")? })
        })
        .collect()
}

pub struct Keys<'a> {
    pub ecos: &'a str,
    pub us: us_feeds::Keys<'a>,
    pub discord: &'a str,
}

async fn fetch_ecos(http: &reqwest::Client, key: &str, item: (&str, &str, &str), end: NaiveDate) -> R<Vec<Point>> {
    let start = end - chrono::Duration::days(OBSERVATION_LOOKBACK_DAYS);
    if key.is_empty() {
        return Err("ECOS_API_KEY is not configured.".into());
    }
    let (stat, cycle, item) = item;
    let url = format!("{ECOS_API_URL}/{key}/json/kr/1/100/{stat}/{cycle}/{}/{}/{item}", start.format("%Y%m%d"), end.format("%Y%m%d"));
    let points = parse_ecos(&get_json(http, &url, &[], "ECOS").await?)?;
    if points.is_empty() { Err("No observations were returned.".into()) } else { Ok(points) }
}

pub fn crossed(operator: &str, threshold: Decimal, previous: Decimal, current: Decimal) -> bool {
    if operator == "above" { previous <= threshold && threshold < current } else { previous >= threshold && threshold > current }
}

pub async fn send_discord_alert(
    http: &reqwest::Client,
    webhook: &str,
    m: &MacroMetric,
    operator: &str,
    threshold: Decimal,
    value: Decimal,
    observed_on: NaiveDate,
) -> R<()> {
    if webhook.is_empty() {
        return Err("DISCORD_WEBHOOK_URL is not configured.".into());
    }
    let op = if operator == "above" { "상향 돌파" } else { "하향 돌파" };
    let content = format!(
        "[거시지표 임계값 알림] {} {op}\n관측값: {value} {unit}\n기준값: {threshold} {unit}\n관측일: {observed_on}\n출처: {}",
        m.name,
        m.source_url,
        unit = m.unit
    );
    let response = http
        .post(webhook)
        .json(&serde_json::json!({"content": content, "allowed_mentions": {"parse": []}}))
        .send()
        .await
        .map_err(|e| format!("Discord webhook request failed: {}", super::describe_error(e)))?;
    if !response.status().is_success() {
        return Err(format!("Discord returned HTTP {}.", response.status().as_u16()));
    }
    Ok(())
}

/// Alerts for rules whose threshold the latest observation crossed.
pub async fn notify_crossed_thresholds(
    db: &PgPool,
    http: &reqwest::Client,
    webhook: &str,
    code: &str,
) -> anyhow::Result<Result<usize, String>> {
    let obs: Vec<(i64, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT id::int8, observed_on, value FROM projects_macroobservation WHERE metric = $1 ORDER BY observed_on DESC LIMIT 2",
    )
    .bind(code)
    .fetch_all(db)
    .await?;
    if obs.len() < 2 {
        return Ok(Ok(0));
    }
    let (current, previous) = (&obs[0], &obs[1]);
    let rules: Vec<(i64, String, Decimal)> = sqlx::query_as(
        "SELECT id::int8, operator, threshold FROM projects_macroalertrule WHERE metric = $1 AND is_active ORDER BY operator, threshold, id",
    )
    .bind(code)
    .fetch_all(db)
    .await?;
    let m = metric(code).expect("known metric");
    let mut delivered = 0;
    for (rule_id, operator, threshold) in rules {
        if !crossed(&operator, threshold, previous.2, current.2) {
            continue;
        }
        let (already,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM projects_macroalertdelivery WHERE rule_id = $1 AND observation_id = $2")
                .bind(rule_id)
                .bind(current.0)
                .fetch_one(db)
                .await?;
        if already > 0 {
            continue;
        }
        if let Err(e) = send_discord_alert(http, webhook, m, &operator, threshold, current.2, current.1).await {
            return Ok(Err(e));
        }
        sqlx::query("INSERT INTO projects_macroalertdelivery (rule_id, observation_id, delivered_at) VALUES ($1, $2, now())")
            .bind(rule_id)
            .bind(current.0)
            .execute(db)
            .await?;
        delivered += 1;
    }
    Ok(Ok(delivered))
}

/// Copy the rates `jobs::fx` has stored as `from` to the metric `to`: the last
/// weeks, or all of them when they take the place of older rows.
pub async fn copy_rates(db: &PgPool, from: &str, to: &str) -> anyhow::Result<R<usize>> {
    let (moved,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM projects_macroobservation WHERE metric = $1 AND source = $2)")
        .bind(to)
        .bind(fx::KEXIM)
        .fetch_one(db)
        .await?;
    let since = moved.then(|| crate::util::today_kst() - chrono::Duration::days(OBSERVATION_LOOKBACK_DAYS));
    let rows: Vec<(NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT observed_on, value FROM projects_macroobservation
         WHERE metric = $1 AND source = $2 AND ($3::date IS NULL OR observed_on >= $3) ORDER BY observed_on",
    )
    .bind(from)
    .bind(fx::KEXIM)
    .bind(since)
    .fetch_all(db)
    .await?;
    if rows.is_empty() {
        return Ok(Err("sync_exchange_rates has stored no recent rates.".into()));
    }
    let points: Vec<Point> = rows.into_iter().map(|(observed_on, value)| Point { observed_on, value }).collect();
    us_feeds::store(db, to, fx::KEXIM, &points, !moved).await?;
    Ok(Ok(points.len()))
}

/// sync_macro_data. Returns Err when any metric or alert failed, after
/// saving everything that did succeed (same as the Django command).
pub async fn sync(db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>) -> anyhow::Result<()> {
    let today = crate::util::today_kst();
    let mut failures = Vec::new();
    let mut saved = 0;
    let mut ok_metrics = Vec::new();
    for m in MACRO_METRICS {
        let stored = match m.origin {
            Origin::Ecos(stat, cycle, item) => match fetch_ecos(http, keys.ecos, (stat, cycle, item), today).await {
                Ok(points) => {
                    us_feeds::store(db, m.code, "", &points, false).await?;
                    Ok(points.len())
                }
                Err(e) => Err(e),
            },
            Origin::Fx(metric) => copy_rates(db, metric, m.code).await?,
            Origin::Us(_) => continue,
        };
        match stored {
            Ok(n) => {
                saved += n;
                ok_metrics.push(m);
            }
            Err(e) => failures.push(format!("{}: {e}", m.name)),
        }
    }
    for feed in [Feed::Oil, Feed::Gas] {
        match us_feeds::sync_feed(db, http, &keys.us, feed, today).await {
            Ok(n) => {
                saved += n;
                ok_metrics.extend(MACRO_METRICS.iter().filter(|m| m.origin == Origin::Us(feed)));
            }
            Err(e) => failures.push(format!("{}: {e}", feed.name())),
        }
    }
    let mut delivered = 0;
    for m in ok_metrics {
        match notify_crossed_thresholds(db, http, keys.discord, m.code).await? {
            Ok(n) => delivered += n,
            Err(e) => failures.push(format!("{} alert: {e}", m.name)),
        }
    }
    println!("Saved {saved} observations; sent {delivered} Discord alert(s).");
    if !failures.is_empty() {
        anyhow::bail!("Macro data sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_ecos() {
        let ecos = json!({"StatisticSearch": {"row": [{"TIME": "20261204", "DATA_VALUE": "1380.5"}]}});
        let p = parse_ecos(ecos.as_object().unwrap()).unwrap();
        assert_eq!(p[0].value.to_string(), "1380.5");
        let none = json!({"RESULT": {"CODE": "INFO-200"}});
        assert!(parse_ecos(none.as_object().unwrap()).unwrap().is_empty());
        let err = json!({"RESULT": {"CODE": "ERROR-100"}});
        assert_eq!(parse_ecos(err.as_object().unwrap()).unwrap_err(), "ECOS returned status unknown.");
    }

    #[test]
    fn threshold_crossing() {
        let d = |s: &str| s.parse::<Decimal>().unwrap();
        assert!(crossed("above", d("1400"), d("1390"), d("1405")));
        assert!(!crossed("above", d("1400"), d("1401"), d("1405")));
        assert!(crossed("below", d("3.0"), d("3.25"), d("2.75")));
    }
}
