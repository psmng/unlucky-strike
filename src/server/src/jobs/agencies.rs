//! US statistics straight from the agencies that make them, all public
//! domain: BLS (CPI, jobs), BEA (PCE prices) and the Federal Reserve Board
//! (FOMC statements). FRED carries the same series, but its terms allow
//! neither commercial use nor keeping its data in a database.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};

use super::macro_data::Point;
use super::{RETRY, get_json, request, request_text};

/// Version 1 needs no key: 25 requests a day, 25 series and 10 years each.
const BLS_API_URL: &str = "https://api.bls.gov/publicAPI/v1/timeseries/data/";
const BEA_API_URL: &str = "https://apps.bea.gov/api/data/";
const FED_STATEMENT_URL: &str = "https://www.federalreserve.gov/newsevents/pressreleases/monetary";

pub const CPI: &str = "CUSR0000SA0";
pub const CPI_NSA: &str = "CUUR0000SA0";
pub const CORE_CPI: &str = "CUSR0000SA0L1E";
pub const CORE_CPI_NSA: &str = "CUUR0000SA0L1E";
pub const UNRATE: &str = "LNS14000000";
/// Total nonfarm employment, thousands, seasonally adjusted.
pub const PAYROLLS: &str = "CES0000000001";
/// PCE price index and the one without food and energy, NIPA table 2.8.4.
pub const PCE: &str = "DPCERG";
pub const CORE_PCE: &str = "DPCCRG";

/// Monthly values in date order (dated the first of the month) per series.
pub type Monthly = HashMap<String, Vec<Point>>;

fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str).map(str::trim)
}

fn month(year: &str, month: &str) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)
}

fn sorted(mut series: Monthly) -> Monthly {
    series.values_mut().for_each(|points| points.sort_by_key(|p| p.observed_on));
    series
}

/// Months without a value ("-": October 2025, never collected) are left out,
/// and so are annual averages (M13).
pub fn parse_bls(payload: &Map<String, Value>) -> Result<Monthly, String> {
    if payload.get("status").and_then(Value::as_str) != Some("REQUEST_SUCCEEDED") {
        let message = payload.get("message").and_then(|m| m.get(0)).and_then(Value::as_str).unwrap_or("no reason given");
        return Err(format!("BLS refused the request: {}", crate::util::truncate_chars(message, 200)));
    }
    let list = payload.get("Results").and_then(|r| r.get("series")).and_then(Value::as_array).ok_or("BLS returned no series.")?;
    let mut out = Monthly::new();
    for series in list {
        let id = text(series, "seriesID").ok_or("BLS returned a series without an id.")?;
        let rows = series.get("data").and_then(Value::as_array).ok_or("BLS returned a series without data.")?;
        let points = out.entry(id.to_string()).or_default();
        for row in rows {
            let (Some(year), Some(period), Some(value)) = (text(row, "year"), text(row, "period"), text(row, "value")) else {
                return Err("BLS returned an invalid observation.".into());
            };
            let Some(observed_on) = period.strip_prefix('M').and_then(|m| month(year, m)) else { continue };
            if value == "-" {
                continue;
            }
            let value = value.replace(',', "").parse::<Decimal>().map_err(|_| "BLS returned an invalid value.")?;
            points.push(Point { observed_on, value });
        }
    }
    Ok(sorted(out))
}

pub async fn bls(http: &reqwest::Client, series: &[&str], from_year: i32, to_year: i32) -> Result<Monthly, String> {
    let body = json!({"seriesid": series, "startyear": from_year.to_string(), "endyear": to_year.to_string()});
    let text = request_text(|| http.post(BLS_API_URL).json(&body), "BLS", RETRY).await?;
    let payload: Value = serde_json::from_str(&text).map_err(|_| "BLS returned invalid JSON.")?;
    parse_bls(payload.as_object().ok_or("BLS returned an invalid response.")?)
}

/// Errors come with status 200 and echo the key: only the description is kept.
pub fn parse_bea(payload: &Map<String, Value>) -> Result<Monthly, String> {
    let api = payload.get("BEAAPI").ok_or("BEA returned an invalid response.")?;
    let results = api.get("Results");
    if let Some(error) = api.get("Error").or_else(|| results.and_then(|r| r.get("Error"))) {
        return Err(format!("BEA refused the request: {}", text(error, "APIErrorDescription").unwrap_or("no reason given")));
    }
    let rows = results.and_then(|r| r.get("Data")).and_then(Value::as_array).ok_or("BEA returned no data.")?;
    let mut out = Monthly::new();
    for row in rows {
        let Some(code) = text(row, "SeriesCode").filter(|c| [PCE, CORE_PCE].contains(c)) else { continue };
        let observed_on = text(row, "TimePeriod").and_then(|t| t.split_once('M')).and_then(|(y, m)| month(y, m));
        let value = text(row, "DataValue").and_then(|v| v.replace(',', "").parse::<Decimal>().ok());
        let (Some(observed_on), Some(value)) = (observed_on, value) else {
            return Err("BEA returned an invalid observation.".into());
        };
        out.entry(code.to_string()).or_default().push(Point { observed_on, value });
    }
    Ok(sorted(out))
}

/// PCE price indices of the given years.
pub async fn bea_pce(http: &reqwest::Client, key: &str, years: std::ops::RangeInclusive<i32>) -> Result<Monthly, String> {
    if key.is_empty() {
        return Err("BEA_API_KEY is not configured.".into());
    }
    let years: Vec<String> = years.map(|y| y.to_string()).collect();
    let params = [
        ("UserID", key.to_string()),
        ("method", "GetData".into()),
        ("datasetname", "NIPA".into()),
        ("TableName", "T20804".into()),
        ("Frequency", "M".into()),
        ("Year", years.join(",")),
        ("ResultFormat", "JSON".into()),
    ];
    parse_bea(&get_json(http, BEA_API_URL, &params, "BEA").await?)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FomcDecision {
    pub lower: f64,
    pub upper: f64,
    /// Percentage points, when the statement says so.
    pub change: Option<f64>,
}

/// "The Committee decided to raise the target range for the federal funds
/// rate by 1/4 percentage point to 4 to 4-1/4 percent".
static DECISION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)decided to (maintain|keep|raise|increase|lower|reduce) the target range for the federal funds rate (?:by ([\d/-]+) percentage points? )?(?:at|to) ([\d/-]+) to ([\d/-]+) percent",
    )
    .unwrap()
});

/// "4", "1/4" and "3-3/4" as numbers.
fn fraction(text: &str) -> Option<f64> {
    let (whole, part) = match text.split_once('-') {
        Some((w, p)) => (w.parse::<f64>().ok()?, Some(p)),
        None if text.contains('/') => (0.0, Some(text)),
        None => (text.parse().ok()?, None),
    };
    let Some(part) = part else { return Some(whole) };
    let (n, d) = part.split_once('/')?;
    let (n, d) = (n.parse::<f64>().ok()?, d.parse::<f64>().ok()?);
    (d > 0.0).then(|| whole + n / d)
}

pub fn parse_fomc(html: &str) -> Option<FomcDecision> {
    let text = crate::util::strip_tags(html);
    // The Board mixes ordinary and non-breaking hyphens in one number.
    let text: String =
        html_escape::decode_html_entities(&text).chars().map(|c| if ('\u{2010}'..='\u{2014}').contains(&c) { '-' } else { c }).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let found = DECISION.captures(&text)?;
    let (lower, upper) = (fraction(&found[3])?, fraction(&found[4])?);
    let change = match found[1].to_lowercase().as_str() {
        "maintain" | "keep" => Some(0.0),
        "raise" | "increase" => found.get(2).and_then(|by| fraction(by.as_str())),
        _ => found.get(2).and_then(|by| fraction(by.as_str())).map(|by| -by),
    };
    (lower < upper).then_some(FomcDecision { lower, upper, change })
}

/// Decision of the meeting that ended on `last_day` (Washington), or None
/// while the statement is not out.
pub async fn fomc_decision(http: &reqwest::Client, last_day: NaiveDate) -> Result<Option<FomcDecision>, String> {
    let url = format!("{FED_STATEMENT_URL}{}a.htm", last_day.format("%Y%m%d"));
    let reply = request(|| http.get(&url), "Federal Reserve", RETRY).await?;
    match reply.status {
        200..=299 => parse_fomc(&reply.body).map(Some).ok_or_else(|| "No rate decision found in the FOMC statement.".into()),
        404 => Ok(None),
        status => Err(format!("Federal Reserve returned HTTP {status}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn at(series: &Monthly, id: &str) -> Vec<(String, String)> {
        series[id].iter().map(|p| (p.observed_on.to_string(), p.value.to_string())).collect()
    }

    #[test]
    fn reads_bls_series() {
        let payload = map(json!({"status": "REQUEST_SUCCEEDED", "message": [], "Results": {"series": [
            {"seriesID": UNRATE, "data": [
                {"year": "2026", "period": "M11", "periodName": "November", "latest": "true", "value": "4.0", "footnotes": [{}]},
                {"year": "2025", "period": "M13", "periodName": "Annual", "value": "4.3", "footnotes": [{}]},
                {"year": "2025", "period": "M10", "periodName": "October", "value": "-", "footnotes": [{"code": "9"}]},
                {"year": "2025", "period": "M09", "periodName": "September", "value": "4.4", "footnotes": [{}]}]},
            {"seriesID": PAYROLLS, "data": [{"year": "2026", "period": "M11", "value": "159209"}]}]}}));
        let got = parse_bls(&payload).unwrap();
        assert_eq!(at(&got, UNRATE), [("2025-09-01".into(), "4.4".into()), ("2026-11-01".into(), "4.0".into())]);
        assert_eq!(at(&got, PAYROLLS), [("2026-11-01".into(), "159209".into())]);
        let refused = map(json!({"status": "REQUEST_NOT_PROCESSED", "message": ["daily threshold reached"], "Results": {}}));
        assert_eq!(parse_bls(&refused).unwrap_err(), "BLS refused the request: daily threshold reached");
    }

    #[test]
    fn reads_bea_prices() {
        let row = |code: &str, period: &str, value: &str| json!({"TableName": "T20804", "SeriesCode": code, "LineNumber": "1", "TimePeriod": period, "DataValue": value});
        let payload = map(json!({"BEAAPI": {"Request": {}, "Results": {"Data": [
            row(PCE, "2026M11", "131.5"), row("DGDSRG", "2026M11", "1,115.2"), row(PCE, "2026M10", "131.4"), row(CORE_PCE, "2026M11", "130.9")]}}}));
        let got = parse_bea(&payload).unwrap();
        assert_eq!(at(&got, PCE), [("2026-10-01".into(), "131.4".into()), ("2026-11-01".into(), "131.5".into())]);
        assert_eq!(got.len(), 2, "only the two price indices");
        // The answer to a bad key, as sent.
        let refused = map(json!({"BEAAPI": {"Request": {"RequestParam": [{"ParameterName": "USERID", "ParameterValue": "secret"}]},
            "Results": {"Error": {"APIErrorCode": "1", "APIErrorDescription": "Invalid Request - Invalid API UserId."}}}}));
        assert_eq!(parse_bea(&refused).unwrap_err(), "BEA refused the request: Invalid Request - Invalid API UserId.");
    }

    #[test]
    fn reads_fomc_statements() {
        let decision = |lower, upper, change| Some(FomcDecision { lower, upper, change });
        // Sentences of the statements of 2026-12-09, 2026-10-28, 2025-12-10 and 2022-07-27.
        let raised = "<p>The Committee decided to raise the target range for the federal funds rate by 1/4 percentage point to 4 to 4-1/4 percent, in support of the Federal Reserve's dual mandate.</p>";
        assert_eq!(parse_fomc(raised), decision(4.0, 4.25, Some(0.25)));
        let held = "<p>The Committee decided to maintain the target range for the federal\n funds rate at 3-3/4 to 4 percent, in support</p><p>Hammack, who preferred to raise the target range for the federal funds rate by 1/4 percentage point at this meeting.</p>";
        assert_eq!(parse_fomc(held), decision(3.75, 4.0, Some(0.0)));
        let cut = "the Committee decided to lower the target range for the federal funds rate by 1/4 percentage point to 3-1/2 to 3\u{2011}3/4&nbsp;percent.";
        assert_eq!(parse_fomc(cut), decision(3.5, 3.75, Some(-0.25)));
        let unsized_move =
            "the Committee decided to raise the target range for the federal funds rate to 2-1/4 to 2-1/2 percent and anticipates";
        assert_eq!(parse_fomc(unsized_move), decision(2.25, 2.5, None));
        let floor = "the Committee decided to lower the target range for the federal funds rate to 0 to 1/4 percent.";
        assert_eq!(parse_fomc(floor), decision(0.0, 0.25, None));
        assert_eq!(parse_fomc("Minutes of the Federal Open Market Committee"), None);
    }
}
