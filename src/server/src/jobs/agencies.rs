//! US figures straight from the agencies that make them: BLS (CPI, jobs), BEA
//! (PCE prices, release dates), the Federal Reserve Board (FOMC statements,
//! H.10 dollar indices), the New York Fed (federal funds rate), the Treasury
//! (yields) and EIA (oil and gas). FRED carries the same series, but its terms
//! allow neither commercial use nor keeping its data in a database.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, Datelike, NaiveDate};
use regex::Regex;
use reqwest::header::USER_AGENT;
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};

use super::macro_data::Point;
use super::{RETRY, get_json, request, request_text};

/// Version 1 needs no key: 25 requests a day, 25 series and 10 years each.
const BLS_API_URL: &str = "https://api.bls.gov/publicAPI/v1/timeseries/data/";
const BEA_API_URL: &str = "https://apps.bea.gov/api/data/";
/// No key needed, unlike the rest of the BEA API.
const BEA_RELEASE_DATES_URL: &str = "https://apps.bea.gov/API/signup/release_dates.json";
const NY_FED_EFFR_URL: &str = "https://markets.newyorkfed.org/api/rates/unsecured/effr/search.json";
const TREASURY_URL: &str = "https://home.treasury.gov/resource-center/data-chart-center/interest-rates/pages/xml";
const H10_URL: &str = "https://www.federalreserve.gov/releases/h10/summary";
const EIA_API_URL: &str = "https://api.eia.gov/v2";
/// EIA's front server answers 403 to a program that gives only a name (seen
/// 2026-12-25), so this says whose it is as well.
const EIA_USER_AGENT: &str = "unluckystrike/1.0 (+https://unluckystrike.com)";
/// Most rows EIA gives in one answer.
const EIA_ROWS: usize = 5000;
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

/// Values in date order per series; monthly ones sit on the first of the month.
pub type SeriesPoints = HashMap<String, Vec<Point>>;

fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str).map(str::trim)
}

fn month(year: &str, month: &str) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)
}

fn sorted(mut series: SeriesPoints) -> SeriesPoints {
    series.values_mut().for_each(|points| points.sort_by_key(|p| p.observed_on));
    series
}

/// Months without a value ("-": October 2025, never collected) are left out,
/// and so are annual averages (M13).
pub fn parse_bls(payload: &Map<String, Value>) -> Result<SeriesPoints, String> {
    if payload.get("status").and_then(Value::as_str) != Some("REQUEST_SUCCEEDED") {
        let message = payload.get("message").and_then(|m| m.get(0)).and_then(Value::as_str).unwrap_or("no reason given");
        return Err(format!("BLS refused the request: {}", crate::util::truncate_chars(message, 200)));
    }
    let list = payload.get("Results").and_then(|r| r.get("series")).and_then(Value::as_array).ok_or("BLS returned no series.")?;
    let mut out = SeriesPoints::new();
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

pub async fn bls(http: &reqwest::Client, series: &[&str], from_year: i32, to_year: i32) -> Result<SeriesPoints, String> {
    let body = json!({"seriesid": series, "startyear": from_year.to_string(), "endyear": to_year.to_string()});
    let text = request_text(|| http.post(BLS_API_URL).json(&body), "BLS", RETRY).await?;
    let payload: Value = serde_json::from_str(&text).map_err(|_| "BLS returned invalid JSON.")?;
    parse_bls(payload.as_object().ok_or("BLS returned an invalid response.")?)
}

/// Errors come with status 200 and echo the key: only the description is kept.
pub fn parse_bea(payload: &Map<String, Value>) -> Result<SeriesPoints, String> {
    let api = payload.get("BEAAPI").ok_or("BEA returned an invalid response.")?;
    let results = api.get("Results");
    if let Some(error) = api.get("Error").or_else(|| results.and_then(|r| r.get("Error"))) {
        return Err(format!("BEA refused the request: {}", text(error, "APIErrorDescription").unwrap_or("no reason given")));
    }
    let rows = results.and_then(|r| r.get("Data")).and_then(Value::as_array).ok_or("BEA returned no data.")?;
    let mut out = SeriesPoints::new();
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
pub async fn bea_pce(http: &reqwest::Client, key: &str, years: std::ops::RangeInclusive<i32>) -> Result<SeriesPoints, String> {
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

/// Dates of the monthly PCE report ("Personal Income and Outlays"), past and
/// scheduled, by the day in Washington.
pub fn parse_pce_dates(payload: &Map<String, Value>) -> Result<Vec<NaiveDate>, String> {
    let list = payload.get("Personal Income and Outlays").and_then(|r| r.get("release_dates")).and_then(Value::as_array);
    let mut dates = list
        .ok_or("BEA returned no PCE release dates.")?
        .iter()
        .map(|at| DateTime::parse_from_rfc3339(at.as_str()?).ok())
        .map(|at| at.map(|at| at.with_timezone(&chrono_tz::America::New_York).date_naive()))
        .collect::<Option<Vec<NaiveDate>>>()
        .ok_or("BEA returned an invalid release date.")?;
    dates.sort_unstable();
    dates.dedup();
    Ok(dates)
}

pub async fn pce_dates(http: &reqwest::Client) -> Result<Vec<NaiveDate>, String> {
    parse_pce_dates(&get_json(http, BEA_RELEASE_DATES_URL, &[], "BEA").await?)
}

/// Series names of [`ny_fed`].
pub const EFFR: &str = "percentRate";
pub const TARGET_LOWER: &str = "targetRateFrom";
pub const TARGET_UPPER: &str = "targetRateTo";

pub fn parse_ny_fed(payload: &Map<String, Value>) -> Result<SeriesPoints, String> {
    let rows = payload.get("refRates").and_then(Value::as_array).ok_or("New York Fed returned no rates.")?;
    let mut out = SeriesPoints::new();
    for row in rows {
        let observed_on = text(row, "effectiveDate").and_then(|d| d.parse().ok()).ok_or("New York Fed returned an invalid date.")?;
        for key in [EFFR, TARGET_LOWER, TARGET_UPPER] {
            let Some(value) = row.get(key).filter(|v| v.is_number()) else { continue };
            let value = value.to_string().parse().map_err(|_| "New York Fed returned an invalid rate.")?;
            out.entry(key.to_string()).or_default().push(Point { observed_on, value });
        }
    }
    Ok(sorted(out))
}

/// Effective federal funds rate and target range of each business day.
pub async fn ny_fed(http: &reqwest::Client, start: NaiveDate, end: NaiveDate) -> Result<SeriesPoints, String> {
    let params = [("startDate", start.to_string()), ("endDate", end.to_string())];
    parse_ny_fed(&get_json(http, NY_FED_EFFR_URL, &params, "New York Fed").await?)
}

/// Par yield curve fields: `BC_10YEAR` and so on, by series name.
static YIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<d:(BC_\d+(?:MONTH|YEAR))(?:\s[^>]*)?>([\d.]+)</d:").unwrap());
static YIELD_DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<d:NEW_DATE[^>]*>(\d{4}-\d{2}-\d{2})").unwrap());

pub fn parse_treasury(xml: &str) -> Result<SeriesPoints, String> {
    if !xml.contains("<feed") {
        return Err("Treasury returned an invalid answer.".into());
    }
    let mut out = SeriesPoints::new();
    for entry in xml.split("<entry>").skip(1) {
        let observed_on = YIELD_DATE.captures(entry).and_then(|c| c[1].parse().ok()).ok_or("Treasury returned a row without a date.")?;
        for field in YIELD.captures_iter(entry) {
            let value = field[2].parse().map_err(|_| "Treasury returned an invalid yield.")?;
            out.entry(field[1].to_string()).or_default().push(Point { observed_on, value });
        }
    }
    Ok(sorted(out))
}

/// Requests that cover `start` to `end`: single months, or whole years when
/// there are more than three months.
pub fn treasury_periods(start: NaiveDate, end: NaiveDate) -> Vec<(&'static str, String)> {
    let months = (end.year() - start.year()) * 12 + end.month() as i32 - start.month() as i32;
    if months > 2 {
        return (start.year()..=end.year()).map(|y| ("field_tdr_date_value", y.to_string())).collect();
    }
    let first = start - chrono::Duration::days(i64::from(start.day()) - 1);
    (0..=months.max(0) as u32)
        .map(|n| ("field_tdr_date_value_month", (first + chrono::Months::new(n)).format("%Y%m").to_string()))
        .collect()
}

/// Daily Treasury par yield curve rates, the "constant maturity" yields.
pub async fn treasury(http: &reqwest::Client, start: NaiveDate, end: NaiveDate) -> Result<SeriesPoints, String> {
    let mut out = SeriesPoints::new();
    for (field, period) in treasury_periods(start, end) {
        let params = [("data", "daily_treasury_yield_curve"), (field, period.as_str())];
        let xml = request_text(|| http.get(TREASURY_URL).query(&params), "Treasury", RETRY).await?;
        for (series, points) in parse_treasury(&xml)? {
            out.entry(series).or_default().extend(points.into_iter().filter(|p| p.observed_on >= start));
        }
    }
    Ok(sorted(out))
}

/// Files of the nominal dollar indices: broad, advanced foreign economies.
pub const DOLLAR_BROAD: &str = "jrxwtfb_nb";
pub const DOLLAR_AFE: &str = "jrxwtfn_nb";

/// `<th id="r1" headers="a1">18-DEC-26 </th><td ...> 125.8799 </td>`
static H10_ROW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<th[^>]*>\s*(\d{1,2}-[A-Z]{3}-\d{2})\s*</th>\s*<td[^>]*>\s*([^<\s]+)\s*</td>").unwrap());

/// Days without a value ("ND", holidays) are left out.
pub fn parse_h10(html: &str) -> Result<Vec<Point>, String> {
    let mut out = Vec::new();
    for row in H10_ROW.captures_iter(html) {
        if &row[2] == "ND" {
            continue;
        }
        let observed_on = NaiveDate::parse_from_str(&row[1], "%d-%b-%y").map_err(|_| "Federal Reserve returned an invalid date.")?;
        let value = row[2].parse().map_err(|_| "Federal Reserve returned an invalid index.")?;
        out.push(Point { observed_on, value });
    }
    if out.is_empty() { Err("Federal Reserve returned no dollar index.".into()) } else { Ok(out) }
}

/// One daily dollar index of the H.10 release. The page always holds all of
/// it since 2006 (900 KB), and changes once a week.
pub async fn dollar_index(http: &reqwest::Client, file: &str, start: NaiveDate) -> Result<Vec<Point>, String> {
    let url = format!("{H10_URL}/{file}.htm");
    let mut points = parse_h10(&request_text(|| http.get(&url), "Federal Reserve", RETRY).await?)?;
    points.retain(|p| p.observed_on >= start);
    Ok(points)
}

pub const WTI: &str = "RWTC";
pub const BRENT: &str = "RBRTE";
pub const HENRY_HUB: &str = "RNGWHHD";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EiaRoute {
    /// Petroleum spot prices.
    Oil,
    /// Natural gas prices.
    Gas,
}

pub fn parse_eia(payload: &Map<String, Value>) -> Result<SeriesPoints, String> {
    let response = payload.get("response").ok_or("EIA returned an invalid response.")?;
    let rows = response.get("data").and_then(Value::as_array).ok_or("EIA returned no data.")?;
    // The total comes as text or as a number.
    let total = response.get("total").map(|t| t.as_str().map_or_else(|| t.to_string(), String::from)).and_then(|t| t.parse::<usize>().ok());
    if total.is_some_and(|t| t > rows.len()) {
        return Err("EIA returned only a part of the period.".into());
    }
    let mut out = SeriesPoints::new();
    for row in rows {
        let (Some(series), Some(period)) = (text(row, "series"), text(row, "period")) else {
            return Err("EIA returned an invalid observation.".into());
        };
        let day = if period.len() == 7 { format!("{period}-01") } else { period.to_string() };
        let observed_on = day.parse().map_err(|_| "EIA returned an invalid date.")?;
        let value = match row.get("value") {
            None | Some(Value::Null) => continue,
            Some(Value::String(s)) => s.trim().parse(),
            Some(other) => other.to_string().parse(),
        };
        let value = value.map_err(|_| "EIA returned an invalid value.")?;
        out.entry(series.to_string()).or_default().push(Point { observed_on, value });
    }
    Ok(sorted(out))
}

/// Spot prices, daily or as monthly averages.
pub async fn eia(
    http: &reqwest::Client,
    key: &str,
    route: EiaRoute,
    series: &[&str],
    monthly: bool,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<SeriesPoints, String> {
    if key.is_empty() {
        return Err("EIA_API_KEY is not configured.".into());
    }
    let path = match route {
        EiaRoute::Oil => "petroleum/pri/spt",
        EiaRoute::Gas => "natural-gas/pri/fut",
    };
    let (frequency, format) = if monthly { ("monthly", "%Y-%m") } else { ("daily", "%Y-%m-%d") };
    let mut params = vec![
        ("api_key", key.to_string()),
        ("frequency", frequency.into()),
        ("data[0]", "value".into()),
        ("start", start.format(format).to_string()),
        ("end", end.format(format).to_string()),
        ("sort[0][column]", "period".into()),
        ("sort[0][direction]", "asc".into()),
        ("length", EIA_ROWS.to_string()),
    ];
    params.extend(series.iter().map(|s| ("facets[series][]", s.to_string())));
    let url = format!("{EIA_API_URL}/{path}/data/");
    let body = request_text(|| http.get(&url).query(&params).header(USER_AGENT, EIA_USER_AGENT), "EIA", RETRY).await?;
    let payload: Value = serde_json::from_str(&body).map_err(|_| "EIA returned invalid JSON.")?;
    parse_eia(payload.as_object().ok_or("EIA returned an invalid response.")?)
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

    fn at(series: &SeriesPoints, id: &str) -> Vec<(String, String)> {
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

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn reads_pce_release_dates() {
        let payload = map(json!({"file_last_modified": "2026-12-23", "Personal Income and Outlays": {"release_dates": [
            "2027-01-28T13:30:00+00:00", "2026-12-23T13:30:00+00:00", "2027-04-29T12:30:00+00:00"]}}));
        assert_eq!(parse_pce_dates(&payload).unwrap(), [day(2026, 12, 23), day(2027, 1, 28), day(2027, 4, 29)]);
        assert!(parse_pce_dates(&map(json!({}))).is_err());
    }

    #[test]
    fn reads_the_federal_funds_rate() {
        let payload = map(json!({"refRates": [
            {"effectiveDate": "2026-12-10", "type": "EFFR", "percentRate": 4.13, "targetRateFrom": 4.0, "targetRateTo": 4.25, "volumeInBillions": 101},
            {"effectiveDate": "2026-12-09", "type": "EFFR", "percentRate": 3.88, "targetRateFrom": 3.75, "targetRateTo": 4.0}]}));
        let got = parse_ny_fed(&payload).unwrap();
        assert_eq!(at(&got, EFFR), [("2026-12-09".into(), "3.88".into()), ("2026-12-10".into(), "4.13".into())]);
        assert_eq!(at(&got, TARGET_UPPER)[1].1, "4.25");
        assert!(parse_ny_fed(&map(json!({"refRates": []}))).unwrap().is_empty());
    }

    #[test]
    fn reads_treasury_yields() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?><feed xml:base="x"><title>DailyTreasuryYieldCurveRateData</title>
<entry><content type="application/xml"><m:properties><d:Id m:type="Edm.Int32">1</d:Id><d:NEW_DATE m:type="Edm.DateTime">2026-12-01T00:00:00</d:NEW_DATE>
<d:BC_1MONTH m:type="Edm.Double">4.01</d:BC_1MONTH><d:BC_10YEAR m:type="Edm.Double">4.32</d:BC_10YEAR><d:BC_30YEAR m:type="Edm.Double">4.9</d:BC_30YEAR>
<d:BC_30YEARDISPLAY m:type="Edm.Double">4.9</d:BC_30YEARDISPLAY></m:properties></content></entry>
<entry><content type="application/xml"><m:properties><d:NEW_DATE m:type="Edm.DateTime">2026-12-02T00:00:00</d:NEW_DATE>
<d:BC_10YEAR m:type="Edm.Double">4.30</d:BC_10YEAR><d:BC_30YEAR m:type="Edm.Double" m:null="true" /></m:properties></content></entry></feed>"#;
        let got = parse_treasury(xml).unwrap();
        assert_eq!(at(&got, "BC_10YEAR"), [("2026-12-01".into(), "4.32".into()), ("2026-12-02".into(), "4.30".into())]);
        assert_eq!(at(&got, "BC_30YEAR").len(), 1, "no value on the second day, and not the DISPLAY field");
        assert!(parse_treasury("<feed></feed>").unwrap().is_empty(), "a month without a business day yet");
        assert!(parse_treasury("<html>").is_err());

        let periods = |a, b| treasury_periods(a, b).into_iter().map(|p| p.1).collect::<Vec<_>>();
        assert_eq!(periods(day(2026, 12, 20), day(2027, 1, 3)), ["202612", "202701"]);
        assert_eq!(periods(day(2027, 1, 31), day(2027, 3, 1)), ["202701", "202702", "202703"]);
        assert_eq!(periods(day(2024, 12, 25), day(2026, 12, 25)), ["2024", "2025", "2026"]);
    }

    #[test]
    fn reads_the_dollar_index_page() {
        let html = "<tr>\n<th id=\"r1\" headers=\"a1\">24-DEC-26 </th>\n<td headers=\"a2 r1\">  125.8799  </td></tr>
<tr><th id=\"r1\" headers=\"a1\">25-DEC-26 </th>\n<td headers=\"a2 r1\">  ND  </td></tr>";
        assert_eq!(parse_h10(html).unwrap(), [Point { observed_on: day(2026, 12, 24), value: "125.8799".parse().unwrap() }]);
        assert!(parse_h10("<html>").is_err());
    }

    #[test]
    fn reads_eia_prices() {
        let row = |period: &str, series: &str, value: Value| json!({"period": period, "series": series, "value": value, "units": "$/BBL"});
        let rows =
            json!([row("2026-12-21", WTI, json!("58.2")), row("2026-12-21", BRENT, json!(61.5)), row("2026-12-22", WTI, Value::Null)]);
        let got = parse_eia(&map(json!({"response": {"total": "3", "data": rows}}))).unwrap();
        assert_eq!((at(&got, WTI).len(), at(&got, BRENT)), (1, vec![("2026-12-21".into(), "61.5".into())]));
        assert!(parse_eia(&map(json!({"response": {"total": "9", "data": rows}}))).is_err(), "cut off");
        let monthly = parse_eia(&map(json!({"response": {"total": 1, "data": [row("1986-01", WTI, json!("22.93"))]}}))).unwrap();
        assert_eq!(at(&monthly, WTI), [("1986-01-01".into(), "22.93".into())]);
    }
}
