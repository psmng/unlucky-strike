//! Daily job: ECOS/FRED macro observations and Discord threshold alerts
//! (port of projects/macro_*.py and sync_macro_data).

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::get_json;

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";
const FRED_API_URL: &str = "https://api.stlouisfed.org/fred/series/observations";
const OBSERVATION_LOOKBACK_DAYS: i64 = 30;

pub struct MacroMetric {
    pub code: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub provider: &'static str,
    pub source_url: &'static str,
    /// ECOS (stat_code, cycle, item_code)
    pub ecos: Option<(&'static str, &'static str, &'static str)>,
    /// FRED series id
    pub fred: Option<&'static str>,
}

pub static MACRO_METRICS: &[MacroMetric] = &[
    MacroMetric {
        code: "usd_krw",
        name: "원/달러 환율",
        unit: "원/USD",
        provider: "ECOS",
        source_url: "https://ecos.bok.or.kr/",
        ecos: Some(("731Y001", "D", "0000001")),
        fred: None,
    },
    MacroMetric {
        code: "bok_base_rate",
        name: "한국은행 기준금리",
        unit: "연 %",
        provider: "ECOS",
        source_url: "https://ecos.bok.or.kr/",
        ecos: Some(("722Y001", "D", "0101000")),
        fred: None,
    },
    MacroMetric {
        code: "wti_oil",
        name: "WTI 원유",
        unit: "USD/배럴",
        provider: "FRED · EIA",
        source_url: "https://fred.stlouisfed.org/series/DCOILWTICO",
        ecos: None,
        fred: Some("DCOILWTICO"),
    },
    MacroMetric {
        code: "brent_oil",
        name: "Brent 원유",
        unit: "USD/배럴",
        provider: "FRED · EIA",
        source_url: "https://fred.stlouisfed.org/series/DCOILBRENTEU",
        ecos: None,
        fred: Some("DCOILBRENTEU"),
    },
    MacroMetric {
        code: "henry_hub_gas",
        name: "Henry Hub 천연가스",
        unit: "USD/MMBtu",
        provider: "FRED · EIA",
        source_url: "https://fred.stlouisfed.org/series/DHHNGSP",
        ecos: None,
        fred: Some("DHHNGSP"),
    },
];

pub fn metric(code: &str) -> Option<&'static MacroMetric> {
    MACRO_METRICS.iter().find(|m| m.code == code)
}

#[derive(Debug, PartialEq)]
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

pub fn parse_fred(payload: &serde_json::Map<String, Value>) -> R<Vec<Point>> {
    let Some(rows) = payload.get("observations").and_then(|o| o.as_array()) else {
        let code = payload
            .get("error_code")
            .map(|c| match c {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .filter(|c| c.chars().all(|ch| ch.is_ascii_digit()))
            .unwrap_or_else(|| "unknown".into());
        return Err(format!("FRED returned status {code}."));
    };
    let mut out = Vec::new();
    for row in rows {
        if !row.is_object() {
            return Err("FRED returned an invalid observation.".into());
        }
        if row.get("value").and_then(|v| v.as_str()) == Some(".") {
            continue;
        }
        out.push(Point { observed_on: parse_date(row.get("date"), "%Y-%m-%d", "FRED")?, value: parse_decimal(row.get("value"), "FRED")? });
    }
    Ok(out)
}

pub struct Keys<'a> {
    pub ecos: &'a str,
    pub fred: &'a str,
    pub discord: &'a str,
}

pub async fn fetch_metric(http: &reqwest::Client, keys: &Keys<'_>, m: &MacroMetric, end: NaiveDate) -> R<Vec<Point>> {
    let start = end - chrono::Duration::days(OBSERVATION_LOOKBACK_DAYS);
    if let Some((stat, cycle, item)) = m.ecos {
        if keys.ecos.is_empty() {
            return Err("ECOS_API_KEY is not configured.".into());
        }
        let url =
            format!("{ECOS_API_URL}/{}/json/kr/1/100/{stat}/{cycle}/{}/{}/{item}", keys.ecos, start.format("%Y%m%d"), end.format("%Y%m%d"));
        return parse_ecos(&get_json(http, &url, &[], "ECOS").await?);
    }
    if keys.fred.is_empty() {
        return Err("FRED_API_KEY is not configured.".into());
    }
    let params = [
        ("series_id", m.fred.unwrap_or_default().to_string()),
        ("api_key", keys.fred.to_string()),
        ("file_type", "json".to_string()),
        ("observation_start", start.to_string()),
        ("observation_end", end.to_string()),
        ("sort_order", "asc".to_string()),
        ("limit", "1000".to_string()),
    ];
    parse_fred(&get_json(http, FRED_API_URL, &params, "FRED").await?)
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

/// sync_macro_data. Returns Err when any metric or alert failed, after
/// saving everything that did succeed (same as the Django command).
pub async fn sync(db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>) -> anyhow::Result<()> {
    let missing: Vec<&str> =
        [("ECOS_API_KEY", keys.ecos), ("FRED_API_KEY", keys.fred)].iter().filter(|(_, v)| v.is_empty()).map(|(n, _)| *n).collect();
    if !missing.is_empty() {
        anyhow::bail!("Missing required environment variable(s): {}", missing.join(", "));
    }
    let today = crate::util::today_kst();
    let mut failures = Vec::new();
    let mut saved = 0;
    let mut ok_metrics = Vec::new();
    for m in MACRO_METRICS {
        match fetch_metric(http, keys, m, today).await {
            Ok(points) if points.is_empty() => failures.push(format!("{}: No observations were returned.", m.name)),
            Ok(points) => {
                // One statement, so one commit (an SD card sync) per metric.
                let dates: Vec<NaiveDate> = points.iter().map(|p| p.observed_on).collect();
                let values: Vec<Decimal> = points.iter().map(|p| p.value).collect();
                sqlx::query(
                    "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
                     SELECT $1, d, v, now() FROM UNNEST($2::date[], $3::numeric[]) AS t(d, v)
                     ON CONFLICT (metric, observed_on) DO UPDATE SET value = EXCLUDED.value, fetched_at = EXCLUDED.fetched_at",
                )
                .bind(m.code)
                .bind(&dates)
                .bind(&values)
                .execute(db)
                .await?;
                saved += points.len();
                ok_metrics.push(m);
            }
            Err(e) => failures.push(format!("{}: {e}", m.name)),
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
    fn parses_ecos_and_fred() {
        let ecos = json!({"StatisticSearch": {"row": [{"TIME": "20261204", "DATA_VALUE": "1380.5"}]}});
        let p = parse_ecos(ecos.as_object().unwrap()).unwrap();
        assert_eq!(p[0].value.to_string(), "1380.5");
        let none = json!({"RESULT": {"CODE": "INFO-200"}});
        assert!(parse_ecos(none.as_object().unwrap()).unwrap().is_empty());
        let err = json!({"RESULT": {"CODE": "ERROR-100"}});
        assert_eq!(parse_ecos(err.as_object().unwrap()).unwrap_err(), "ECOS returned status unknown.");
        let fred = json!({"observations": [{"date": "2026-12-01", "value": "."}, {"date": "2026-12-02", "value": "70.12"}]});
        let p = parse_fred(fred.as_object().unwrap()).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].observed_on, NaiveDate::from_ymd_opt(2026, 12, 2).unwrap());
    }

    #[test]
    fn threshold_crossing() {
        let d = |s: &str| s.parse::<Decimal>().unwrap();
        assert!(crossed("above", d("1400"), d("1390"), d("1405")));
        assert!(!crossed("above", d("1400"), d("1401"), d("1405")));
        assert!(crossed("below", d("3.0"), d("3.25"), d("2.75")));
    }
}
