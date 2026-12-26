//! World data job: real effective exchange rates, central bank policy rates,
//! house prices and household debt of the Bank for International Settlements,
//! and futures positions of the U.S. CFTC, stored as `projects_macroobservation` rows (metrics in
//! [`crate::world`]).
//!
//! Terms, read in full on 2026-12-26: BIS statistics may be used without
//! restriction when the BIS is cited, translations are marked as not
//! official, no endorsement is implied, and nothing extra is charged for them
//! (data.bis.org/help/legal). The documents of the data sets refer to those
//! terms and add how to cite: selected house prices like the export of the
//! data portal, which names the data set (pp_selected_documentation.pdf);
//! policy rates and credit with the national source (cbpol_doc.pdf,
//! credpriv_doc.pdf), credit also as "BIS total credit statistics". CFTC data
//! is in the public domain (cftc.gov/WebPolicy).
//!
//! The BIS offers each data set as one zip, small enough to read whole, and
//! revises older values, so its series are made equal to the file every day;
//! only rows that differ are written.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::time::Duration;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::PgPool;

use super::macro_data::Point;
use super::{RETRY, request_bytes, request_text};
use crate::world::{self, AREAS, DEBT_AREAS, FUTURES, POLICY_AREAS, futures_metric, policy_metric, reer_metric};

const BIS: &str = "https://data.bis.org/static/bulk";
/// Commitments of Traders, legacy report, futures only.
const CFTC: &str = "https://publicreporting.cftc.gov/resource/6dca-aqww.json";
/// The files are up to 2 MB, more than the usual 13 s may allow on a bad day.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(90);
/// Unpacked size at which a file can't be what we expect (now 10 MB).
const MAX_CSV: u64 = 100_000_000;

const POLICY_SINCE: NaiveDate = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
/// Enough for a 30-year view of house prices and debt.
const HOUSING_SINCE: NaiveDate = NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
const FUTURES_SINCE: NaiveDate = NaiveDate::from_ymd_opt(2016, 1, 1).unwrap();
/// Rows of one CFTC answer: 8 contracts a week, enough until the late 2030s.
const FUTURES_LIMIT: usize = 10_000;

/// Metric -> its values in date order.
pub type SeriesMap = BTreeMap<String, Vec<Point>>;

/// Fields of one CSV line. Quoted fields may hold commas and doubled quotes;
/// the BIS files have no line breaks inside fields.
fn fields(line: &str) -> Vec<Cow<'_, str>> {
    let mut out = Vec::new();
    let mut rest = line;
    loop {
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut end = 0;
            while let Some(i) = quoted[end..].find('"') {
                end += i;
                if !quoted[end + 1..].starts_with('"') {
                    break;
                }
                end += 2;
            }
            let (value, after) = quoted.split_at(end);
            out.push(if value.contains("\"\"") { Cow::Owned(value.replace("\"\"", "\"")) } else { Cow::Borrowed(value) });
            match after.strip_prefix('"').unwrap_or(after).strip_prefix(',') {
                Some(next) => rest = next,
                None => return out,
            }
        } else {
            match rest.split_once(',') {
                Some((value, next)) => {
                    out.push(Cow::Borrowed(value));
                    rest = next;
                }
                None => {
                    out.push(Cow::Borrowed(rest));
                    return out;
                }
            }
        }
    }
}

/// First day of a BIS period: "2026-11", "2026-Q3" or "2026-12-21".
fn period(text: &str) -> Option<NaiveDate> {
    match text.len() {
        7 if text.as_bytes()[5] == b'Q' => {
            let quarter: u32 = text[6..].parse().ok()?;
            NaiveDate::from_ymd_opt(text[..4].parse().ok()?, (quarter * 3).checked_sub(2)?, 1)
        }
        7 => NaiveDate::parse_from_str(&format!("{text}-01"), "%Y-%m-%d").ok(),
        10 => NaiveDate::parse_from_str(text, "%Y-%m-%d").ok(),
        _ => None,
    }
}

/// Series of a BIS "csv_col" file (one line per series, one column per
/// period) whose columns match every pair of `filter`, by reference area.
fn bis_series(csv: &str, area_column: &str, filter: &[(&str, &str)]) -> Result<HashMap<String, Vec<Point>>, String> {
    let mut lines = csv.lines();
    let header = fields(lines.next().unwrap_or_default().trim_start_matches('\u{feff}'));
    let column = |name: &str| header.iter().position(|h| h == name).ok_or(format!("BIS file has no column {name}."));
    let area = column(area_column)?;
    let filter = filter.iter().map(|(name, value)| Ok((column(name)?, *value))).collect::<Result<Vec<_>, String>>()?;
    let periods: Vec<(usize, NaiveDate)> = header.iter().enumerate().filter_map(|(i, h)| Some((i, period(h)?))).collect();
    let mut out = HashMap::new();
    for line in lines {
        let row = fields(line);
        let cell = |i: usize| row.get(i).map(|c| c.trim()).unwrap_or_default();
        if !filter.iter().all(|(i, value)| cell(*i) == *value) {
            continue;
        }
        // Blank and "NaN" cells have no value.
        let mut points: Vec<Point> =
            periods.iter().filter_map(|(i, day)| Some(Point { observed_on: *day, value: cell(*i).parse().ok()? })).collect();
        points.sort_by_key(|p| p.observed_on);
        out.insert(cell(area).to_string(), points);
    }
    Ok(out)
}

/// `series` of every wanted area under its metric name, or which are missing.
fn wanted(
    mut series: HashMap<String, Vec<Point>>,
    areas: impl Iterator<Item = (&'static str, String)>,
    source: &str,
) -> Result<SeriesMap, String> {
    let (mut out, mut missing) = (SeriesMap::new(), Vec::new());
    for (area, metric) in areas {
        match series.remove(area).filter(|points| !points.is_empty()) {
            Some(points) => {
                out.insert(metric, points);
            }
            None => missing.push(area),
        }
    }
    if missing.is_empty() { Ok(out) } else { Err(format!("{source} has nothing for {}.", missing.join(", "))) }
}

/// Real, broad-basket, monthly indices of WS_EER.
pub fn parse_reer(csv: &str) -> Result<SeriesMap, String> {
    let series = bis_series(csv, "REF_AREA", &[("FREQ", "M"), ("EER_TYPE", "R"), ("EER_BASKET", "B")])?;
    wanted(series, AREAS.iter().map(|a| (a.code, reer_metric(a.code))), "BIS effective exchange rates")
}

/// Daily policy rates of WS_CBPOL since 2000: the days they changed, and the
/// latest day so that pages can say how current they are.
pub fn parse_policy(csv: &str) -> Result<SeriesMap, String> {
    let mut series = bis_series(csv, "REF_AREA", &[("FREQ", "D")])?;
    for points in series.values_mut() {
        let last = points.last().cloned();
        points.retain(|p| p.observed_on >= POLICY_SINCE);
        points.dedup_by(|next, kept| next.value == kept.value);
        if let Some(last) = last.filter(|l| points.last().is_some_and(|p| p.observed_on < l.observed_on)) {
            points.push(last);
        }
    }
    wanted(series, POLICY_AREAS.iter().filter_map(|a| Some((a.0, policy_metric(a.0)?))), "BIS policy rates")
}

/// Real and nominal house price indices of WS_SPP.
pub fn parse_house_prices(csv: &str) -> Result<SeriesMap, String> {
    let mut out = SeriesMap::new();
    for (value, metric) in [("R", world::real_house_metric as fn(&str) -> String), ("N", world::nominal_house_metric)] {
        let series = since(bis_series(csv, "REF_AREA", &[("FREQ", "Q"), ("VALUE", value), ("UNIT_MEASURE", "628")])?);
        out.extend(wanted(series, world::house_price_areas().map(|a| (a.code, metric(a.code))), "BIS house prices")?);
    }
    Ok(out)
}

/// Credit to households from all lenders in percent of GDP, of WS_TC.
pub fn parse_household_debt(csv: &str) -> Result<SeriesMap, String> {
    let filter = [("FREQ", "Q"), ("TC_BORROWERS", "H"), ("TC_LENDERS", "A"), ("VALUATION", "M"), ("UNIT_TYPE", "770"), ("TC_ADJUST", "A")];
    let series = since(bis_series(csv, "BORROWERS_CTY", &filter)?);
    wanted(series, DEBT_AREAS.iter().map(|a| (a.0, world::debt_metric(a.0))), "BIS household debt")
}

fn since(mut series: HashMap<String, Vec<Point>>) -> HashMap<String, Vec<Point>> {
    for points in series.values_mut() {
        points.retain(|p| p.observed_on >= HOUSING_SINCE);
    }
    series
}

#[derive(Deserialize)]
struct FuturesRow {
    report_date_as_yyyy_mm_dd: String,
    cftc_contract_market_code: String,
    noncomm_positions_long_all: String,
    noncomm_positions_short_all: String,
}

/// Net positions (long minus short) by metric.
pub fn parse_futures(body: &str) -> Result<SeriesMap, String> {
    let rows: Vec<FuturesRow> = serde_json::from_str(body).map_err(|_| "CFTC returned an invalid response.".to_string())?;
    if rows.len() >= FUTURES_LIMIT {
        return Err("CFTC returned more rows than one request holds.".into());
    }
    let mut series: HashMap<String, Vec<Point>> = HashMap::new();
    for row in rows {
        let day = row.report_date_as_yyyy_mm_dd.get(..10).and_then(period);
        let number = |text: &str| text.trim().parse::<Decimal>().ok();
        let (Some(observed_on), Some(long), Some(short)) =
            (day, number(&row.noncomm_positions_long_all), number(&row.noncomm_positions_short_all))
        else {
            return Err(format!("CFTC row of {} has no position.", row.report_date_as_yyyy_mm_dd));
        };
        series.entry(row.cftc_contract_market_code).or_default().push(Point { observed_on, value: long - short });
    }
    wanted(series, FUTURES.iter().filter_map(|(slug, code)| Some((*code, futures_metric(slug)?))), "CFTC positions")
}

/// The CSV inside a BIS zip.
fn unzip(zip: Vec<u8>) -> Result<String, String> {
    let read = || -> anyhow::Result<String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
        let mut text = String::new();
        archive.by_index(0)?.take(MAX_CSV).read_to_string(&mut text)?;
        Ok(text)
    };
    read().map_err(|e| format!("BIS file could not be unpacked: {e}"))
}

/// Make the stored rows of these metrics equal to `series`; rows that already
/// are stay untouched. Number of rows written or deleted.
pub async fn replace(db: &PgPool, source: &str, series: &SeriesMap) -> anyhow::Result<u64> {
    let rows = || series.iter().flat_map(|(metric, points)| points.iter().map(move |p| (metric.as_str(), p)));
    let metrics: Vec<&str> = rows().map(|r| r.0).collect();
    let dates: Vec<NaiveDate> = rows().map(|r| r.1.observed_on).collect();
    let values: Vec<Decimal> = rows().map(|r| r.1.value).collect();
    let mut tx = db.begin().await?;
    let deleted = sqlx::query(
        "DELETE FROM projects_macroobservation o WHERE metric = ANY($3)
         AND NOT EXISTS (SELECT 1 FROM UNNEST($1::text[], $2::date[]) AS t(m, d) WHERE m = o.metric AND d = o.observed_on)",
    )
    .bind(&metrics)
    .bind(&dates)
    .bind(series.keys().collect::<Vec<_>>())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let written = upsert(&mut tx, source, &metrics, &dates, &values).await?;
    tx.commit().await?;
    Ok(deleted + written)
}

/// Add these rows, or update the ones whose value changed.
async fn upsert(
    tx: &mut sqlx::PgConnection,
    source: &str,
    metrics: &[&str],
    dates: &[NaiveDate],
    values: &[Decimal],
) -> anyhow::Result<u64> {
    let done = sqlx::query(
        "INSERT INTO projects_macroobservation AS o (metric, observed_on, value, fetched_at, source)
         SELECT m, d, v, now(), $4 FROM UNNEST($1::text[], $2::date[], $3::numeric[]) AS t(m, d, v)
         ON CONFLICT (metric, observed_on) DO UPDATE
         SET value = EXCLUDED.value, fetched_at = EXCLUDED.fetched_at, source = EXCLUDED.source
         WHERE o.value IS DISTINCT FROM EXCLUDED.value",
    )
    .bind(metrics)
    .bind(dates)
    .bind(values)
    .bind(source)
    .execute(tx)
    .await?;
    Ok(done.rows_affected())
}

async fn bis(
    db: &PgPool,
    http: &reqwest::Client,
    base: &str,
    name: &str,
    parse: fn(&str) -> Result<SeriesMap, String>,
) -> Result<u64, String> {
    let url = format!("{base}/{name}_csv_col.zip");
    let zip = request_bytes(|| http.get(&url).timeout(DOWNLOAD_TIMEOUT), &format!("BIS {name}"), RETRY).await?;
    // Ten megabytes of text: off the async threads.
    let series = tokio::task::spawn_blocking(move || parse(&unzip(zip)?)).await.map_err(|e| e.to_string())??;
    replace(db, "bis", &series).await.map_err(|e| format!("BIS {name}: {e}"))
}

async fn futures(db: &PgPool, http: &reqwest::Client, url: &str) -> Result<u64, String> {
    let codes: Vec<String> = FUTURES.iter().map(|f| format!("'{}'", f.1)).collect();
    let params = [
        (
            "$select",
            "report_date_as_yyyy_mm_dd,cftc_contract_market_code,noncomm_positions_long_all,noncomm_positions_short_all".to_string(),
        ),
        ("$where", format!("cftc_contract_market_code in({}) AND report_date_as_yyyy_mm_dd >= '{FUTURES_SINCE}'", codes.join(","))),
        ("$order", "report_date_as_yyyy_mm_dd".to_string()),
        ("$limit", FUTURES_LIMIT.to_string()),
    ];
    let body = request_text(|| http.get(url).query(&params).timeout(DOWNLOAD_TIMEOUT), "CFTC", RETRY).await?;
    replace(db, "cftc", &parse_futures(&body)?).await.map_err(|e| format!("CFTC: {e}"))
}

/// sync_world_data.
pub async fn sync(db: &PgPool, http: &reqwest::Client) -> anyhow::Result<()> {
    sync_from(db, http, BIS, CFTC).await
}

/// [`sync`] against other servers (tests). Each source is saved on its own,
/// so one that is down does not hold up the others.
pub async fn sync_from(db: &PgPool, http: &reqwest::Client, bis_base: &str, cftc: &str) -> anyhow::Result<()> {
    let outcomes = [
        ("real exchange rates", bis(db, http, bis_base, "WS_EER", parse_reer).await),
        ("policy rates", bis(db, http, bis_base, "WS_CBPOL", parse_policy).await),
        ("house prices", bis(db, http, bis_base, "WS_SPP", parse_house_prices).await),
        ("household debt", bis(db, http, bis_base, "WS_TC", parse_household_debt).await),
        ("futures positions", futures(db, http, cftc).await),
    ];
    let mut errors = Vec::new();
    for (name, outcome) in outcomes {
        match outcome {
            Ok(changed) => println!("World data: {changed} row(s) of {name} changed."),
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() { Ok(()) } else { anyhow::bail!(errors.join(" ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> NaiveDate {
        period(text).unwrap()
    }

    fn values(points: &[Point]) -> Vec<(NaiveDate, String)> {
        points.iter().map(|p| (p.observed_on, p.value.to_string())).collect()
    }

    #[test]
    fn csv_fields() {
        assert_eq!(fields(r#"a,"b, c",,"say ""hi""",d"#), ["a", "b, c", "", r#"say "hi""#, "d"]);
        assert_eq!(fields("a,"), ["a", ""]);
        assert_eq!(fields(r#""x""#), ["x"]);
        assert_eq!(fields(r#""","#), ["", ""]);
    }

    /// A WS_EER file: monthly and daily columns are mixed, as in the real one.
    fn eer(areas: &[&str]) -> String {
        let mut csv = "FREQ,EER_TYPE,EER_BASKET,REF_AREA,Reference area,2026-10,2026-11,2026-11-30\n".to_string();
        for area in areas {
            csv += &format!("M,R,B,{area},\"Name, of {area}\",95.5,95.09,\nM,N,B,{area},x,1,1,\nM,R,N,{area},x,2,2,\nD,R,B,{area},x,,,3\n");
        }
        csv
    }

    #[test]
    fn real_rates_of_the_broad_basket() {
        let all: Vec<&str> = AREAS.iter().map(|a| a.code).collect();
        let series = parse_reer(&eer(&all)).unwrap();
        assert_eq!(series.len(), 64);
        assert_eq!(values(&series["reer_kr"]), [(d("2026-10"), "95.5".to_string()), (d("2026-11"), "95.09".to_string())]);
        // A file that lost countries is refused whole, not half stored.
        let error = parse_reer(&eer(&all[1..])).unwrap_err();
        assert_eq!(error, "BIS effective exchange rates has nothing for AE.");
        assert_eq!(parse_reer("<html>").unwrap_err(), "BIS file has no column REF_AREA.");
    }

    #[test]
    fn policy_rates_keep_changes_and_the_last_day() {
        let mut csv = "FREQ,REF_AREA,1999-12-31,2026-12-17,2026-12-18,2026-12-19,2026-12-20,2026-12-21\n".to_string();
        for (area, _) in POLICY_AREAS {
            let row = if *area == "JP" { "0.15,1.25,1.25,NaN,1.5,1.5" } else { "2,3,3,3,3,3" };
            csv += &format!("D,{area},{row}\nM,{area},,,,,,9\n");
        }
        let series = parse_policy(&csv).unwrap();
        assert_eq!(series.len(), POLICY_AREAS.len());
        let expected = [("2026-12-17", "1.25"), ("2026-12-20", "1.5"), ("2026-12-21", "1.5")];
        assert_eq!(values(&series["pr_jp"]), expected.map(|(day, v)| (d(day), v.to_string())));
        assert_eq!(values(&series["pr_xm"]), [(d("2026-12-17"), "3".to_string()), (d("2026-12-21"), "3".to_string())]);
    }

    #[test]
    fn quarters() {
        assert_eq!((d("2026-Q1").to_string(), d("2026-Q4").to_string()), ("2026-01-01".into(), "2026-10-01".into()));
        assert_eq!((period("2026-Q0"), period("2026-Q5"), period("2026-QX")), (None, None, None));
    }

    #[test]
    fn house_prices_and_debt() {
        let mut csv = "FREQ,REF_AREA,VALUE,UNIT_MEASURE,1989-Q4,2026-Q1,2026-Q2\n".to_string();
        for area in AREAS {
            csv += &format!("Q,{0},R,628,50,101.5,\nQ,{0},N,628,40,150,151\nQ,{0},R,771,9,9,9\n", area.code);
        }
        let series = parse_house_prices(&csv).unwrap();
        assert_eq!(series.len(), 57 * 2);
        assert_eq!(values(&series["hpr_kr"]), [(d("2026-Q1"), "101.5".to_string())], "blank quarters and old ones are left out");
        assert_eq!(series["hpn_kr"].len(), 2);

        let mut csv = "FREQ,BORROWERS_CTY,TC_BORROWERS,TC_LENDERS,VALUATION,UNIT_TYPE,TC_ADJUST,2026-Q2\n".to_string();
        for (area, _) in DEBT_AREAS {
            csv += &format!("Q,{area},H,A,M,770,A,81\nQ,{area},N,A,M,770,A,110\nQ,{area},H,A,M,799,A,5\n");
        }
        let series = parse_household_debt(&csv).unwrap();
        assert_eq!(series.len(), 43);
        assert_eq!(values(&series["hhd_kr"]), [(d("2026-Q2"), "81".to_string())]);
    }

    fn futures_row(code: &str, day: &str, long: &str, short: &str) -> String {
        format!(
            r#"{{"report_date_as_yyyy_mm_dd":"{day}T00:00:00.000","cftc_contract_market_code":"{code}","noncomm_positions_long_all":"{long}","noncomm_positions_short_all":"{short}"}}"#
        )
    }

    #[test]
    fn net_futures_positions() {
        let mut rows: Vec<String> = FUTURES.iter().map(|f| futures_row(f.1, "2026-12-21", "162988", "145476")).collect();
        rows.push(futures_row("999999", "2026-12-21", "1", "2"));
        let body = |rows: &[String]| format!("[{}]", rows.join(","));
        let series = parse_futures(&body(&rows)).unwrap();
        assert_eq!(series.len(), FUTURES.len());
        assert_eq!(values(&series["cot_jpy"]), [(d("2026-12-21"), "17512".to_string())]);
        assert!(parse_futures(&body(&rows[1..])).unwrap_err().contains("097741"));
        assert!(parse_futures(r#"{"error":true}"#).unwrap_err().contains("invalid"));
    }
}
