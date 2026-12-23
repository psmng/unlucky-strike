//! Daily job: upcoming IPO subscription schedules from OpenDART
//! (port of projects/dart_calendar.py and sync_finance_calendar).

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use chrono::NaiveDate;
use fancy_regex::Regex;
use serde_json::{Map, Value};
use sqlx::PgPool;

use super::{Outage, dart_filing, get_json};

const API: &str = "https://opendart.fss.or.kr/api";
const FILING_LOOKBACK_DAYS: i64 = 90;
/// Days a result report (증권발행실적보고서) may come after the subscription.
const RESULT_DAYS: i64 = 30;
/// Raise it when `dart_filing` reads more or better, so stored filings are
/// read again.
const PARSER: i64 = 1;
const PAGE_SIZE: i64 = 100;
const MAX_PAGES: i64 = 100;

static DATE_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?<!\d)(?P<year>\d{4})(?:",
        r"\s*[./-]\s*(?P<month_sep>\d{1,2})\s*[./-]\s*(?P<day_sep>\d{1,2})|",
        r"\s*년\s*(?P<month_ko>\d{1,2})\s*월\s*(?P<day_ko>\d{1,2})\s*일?|",
        r"(?P<month_compact>\d{2})(?P<day_compact>\d{2})",
        r")(?!\d)"
    ))
    .unwrap()
});
static DIGITS8: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\d{8}$").unwrap());
static DIGITS14: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\d{14}$").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct IpoSchedule {
    pub receipt_no: String,
    pub corp_code: String,
    pub company_name: String,
    pub subscription_start: NaiveDate,
    pub subscription_end: NaiveDate,
    pub payment_date: Option<NaiveDate>,
    pub announcement_date: Option<NaiveDate>,
    pub allotment_date: Option<NaiveDate>,
    /// Offer details from the same filing (see `parse_details`).
    pub details: Value,
}

/// Where and how OpenDART is asked.
struct Dart<'a> {
    base: &'a str,
    http: &'a reqwest::Client,
    api_key: &'a str,
}

impl Dart<'_> {
    async fn json(&self, operation: &str, mut params: Vec<(&str, String)>) -> R<Map<String, Value>> {
        params.push(("crtfc_key", self.api_key.to_string()));
        get_json(self.http, &format!("{}/{operation}.json", self.base), &params, "OpenDART").await
    }

    async fn document(&self, receipt_no: &str) -> R<String> {
        dart_filing::fetch(self.http, &format!("{}/document.xml", self.base), self.api_key, receipt_no).await
    }
}

/// One row of the filing list.
#[derive(Debug, Clone, PartialEq)]
struct Filing {
    receipt_no: String,
    corp_code: String,
    /// Not on a market yet, i.e. the company is going public.
    unlisted: bool,
    report_name: String,
}

impl Filing {
    /// The filing day is the start of the receipt number.
    fn filed_on(&self) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(self.receipt_no.get(..8)?, "%Y%m%d").ok()
    }
}

/// A stored offering, as far as its later filings go.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Stored {
    receipt_no: String,
    corp_code: String,
    company_name: String,
    subscription_start: NaiveDate,
    subscription_end: NaiveDate,
    terms_receipt: String,
    terms_parser: i64,
    result_receipt: String,
    result_parser: i64,
    /// Price in the structured data: the bottom of the range.
    low: Option<String>,
}

/// The filings that decide what a page says about an offering.
#[derive(Debug, PartialEq, Default)]
struct Outcome<'a> {
    withdrawn: Option<&'a Filing>,
    final_terms: Option<&'a Filing>,
    result: Option<&'a Filing>,
}

fn outcome<'a>(filings: &'a [Filing], offering: &Stored) -> Outcome<'a> {
    let latest = |kind: &str, fits: &dyn Fn(&Filing, NaiveDate) -> bool| {
        filings
            .iter()
            .filter(|f| f.corp_code == offering.corp_code && f.report_name.contains(kind) && f.filed_on().is_some_and(|day| fits(f, day)))
            .max_by(|a, b| a.receipt_no.cmp(&b.receipt_no))
    };
    let (start, end) = (offering.subscription_start, offering.subscription_end);
    Outcome {
        // A company may withdraw and file again: only a later withdrawal counts.
        withdrawn: latest("철회신고서", &|f, _| f.receipt_no > offering.receipt_no),
        final_terms: latest("[발행조건확정]증권신고서", &|f, day| f.receipt_no >= offering.receipt_no && day <= end),
        result: latest("증권발행실적보고서", &|_, day| day >= start && day <= end + chrono::Duration::days(RESULT_DAYS)),
    }
}

type R<T> = Result<T, String>;

fn check_status(payload: &Map<String, Value>) -> R<()> {
    match payload.get("status").and_then(|s| s.as_str()) {
        Some("000") => Ok(()),
        _ => Err("OpenDART rejected the calendar request.".into()),
    }
}

/// Upcoming offerings, and what went wrong for single companies: one odd
/// filing must not hold back everyone else's schedule until it ages out.
async fn fetch_ipo_schedules(
    dart: &Dart<'_>,
    filings: &[Filing],
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> (Vec<IpoSchedule>, Vec<String>) {
    let mut seen = HashSet::new();
    let corp_codes: Vec<&str> = filings.iter().filter(|f| f.unlisted).map(|f| f.corp_code.as_str()).filter(|c| seen.insert(*c)).collect();

    let mut schedules: BTreeMap<String, IpoSchedule> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut problems = Vec::new();
    let mut outage = Outage::default();
    for corp_code in corp_codes {
        let found = company_schedules(dart, corp_code, start_date, end_date).await;
        outage.note(found.as_ref().err().map(String::as_str));
        match found {
            Ok(found) => {
                for schedule in found {
                    if !schedules.contains_key(&schedule.receipt_no) {
                        order.push(schedule.receipt_no.clone());
                    }
                    schedules.insert(schedule.receipt_no.clone(), schedule);
                }
            }
            Err(e) => problems.push(format!("{corp_code}: {e}")),
        }
        if outage.is_down() {
            problems.push("OpenDART is down; the rest was not tried".into());
            break;
        }
    }
    (order.into_iter().filter_map(|k| schedules.remove(&k)).collect(), problems)
}

/// Offerings of one company still open or ahead on `end_date`.
async fn company_schedules(dart: &Dart<'_>, corp_code: &str, start_date: NaiveDate, end_date: NaiveDate) -> R<Vec<IpoSchedule>> {
    let params = vec![
        ("corp_code", corp_code.to_string()),
        ("bgn_de", start_date.format("%Y%m%d").to_string()),
        ("end_de", end_date.format("%Y%m%d").to_string()),
    ];
    let payload = dart.json("estkRs", params).await?;
    if payload.get("status").and_then(|s| s.as_str()) == Some("013") {
        return Ok(Vec::new());
    }
    check_status(&payload)?;
    let mut out = Vec::new();
    for record in general_records(&payload)? {
        if let Some(mut schedule) = parse_schedule(record, end_date)? {
            schedule.details = parse_details(&payload, &schedule.receipt_no);
            out.push(schedule);
        }
    }
    Ok(out)
}

async fn fetch_equity_filings(dart: &Dart<'_>, start: NaiveDate, end: NaiveDate) -> R<Vec<Filing>> {
    let params = |page: i64| {
        vec![
            ("bgn_de", start.format("%Y%m%d").to_string()),
            ("end_de", end.format("%Y%m%d").to_string()),
            ("pblntf_ty", "C".to_string()),
            ("pblntf_detail_ty", "C001".to_string()),
            ("sort", "date".to_string()),
            ("sort_mth", "desc".to_string()),
            ("page_count", PAGE_SIZE.to_string()),
            ("page_no", page.to_string()),
        ]
    };
    let first = dart.json("list", params(1)).await?;
    if first.get("status").and_then(|s| s.as_str()) == Some("013") {
        return Ok(Vec::new());
    }
    check_status(&first)?;
    let total =
        first.get("total_count").and_then(|v| v.as_i64()).filter(|v| *v >= 0).ok_or("OpenDART returned an invalid filing count.")?;
    let pages = (total + PAGE_SIZE - 1) / PAGE_SIZE;
    if pages > MAX_PAGES {
        return Err("OpenDART returned too many filings to process.".into());
    }
    let mut filings = filing_rows(&first)?;
    for page in 2..=pages {
        let payload = dart.json("list", params(page)).await?;
        check_status(&payload)?;
        filings.extend(filing_rows(&payload)?);
    }
    Ok(filings)
}

fn filing_rows(payload: &Map<String, Value>) -> R<Vec<Filing>> {
    let rows = payload.get("list").and_then(|l| l.as_array()).ok_or("OpenDART returned an invalid filing list.")?;
    let mut out = Vec::new();
    for row in rows {
        let row = row.as_object().ok_or("OpenDART returned an invalid filing.")?;
        let corp_code = row
            .get("corp_code")
            .and_then(|v| v.as_str())
            .filter(|c| DIGITS8.is_match(c))
            .ok_or("OpenDART returned an invalid company code.")?;
        let class = row.get("corp_cls").and_then(|v| v.as_str()).unwrap_or("");
        if !["Y", "K", "N", "E"].contains(&class) {
            return Err("OpenDART returned an invalid company class.".into());
        }
        let receipt_no = row
            .get("rcept_no")
            .and_then(|v| v.as_str())
            .filter(|r| DIGITS14.is_match(r))
            .ok_or("OpenDART returned an invalid receipt number.")?;
        out.push(Filing {
            receipt_no: receipt_no.to_string(),
            corp_code: corp_code.to_string(),
            unlisted: class == "E",
            report_name: row.get("report_nm").and_then(|v| v.as_str()).unwrap_or("").split_whitespace().collect(),
        });
    }
    Ok(out)
}

fn general_records(payload: &Map<String, Value>) -> R<Vec<&Value>> {
    if let Some(groups) = payload.get("group").and_then(|g| g.as_array()) {
        for group in groups {
            if group.get("title").and_then(|t| t.as_str()) == Some("일반사항") {
                let rows = group.get("list").and_then(|l| l.as_array()).ok_or("OpenDART returned an invalid schedule list.")?;
                return Ok(rows.iter().collect());
            }
        }
        return Err("OpenDART omitted the general schedule information.".into());
    }
    let rows = payload.get("list").and_then(|l| l.as_array()).ok_or("OpenDART returned an invalid schedule list.")?;
    Ok(rows.iter().collect())
}

pub fn parse_schedule(record: &Value, today: NaiveDate) -> R<Option<IpoSchedule>> {
    let record = record.as_object().ok_or("OpenDART returned an invalid IPO schedule.")?;
    let s = |k: &str| record.get(k).and_then(|v| v.as_str());
    let (receipt_no, corp_code, company) = (s("rcept_no"), s("corp_code"), s("corp_name"));
    let (Some(receipt_no), Some(corp_code), Some(company)) = (receipt_no, corp_code, company) else {
        return Err("OpenDART returned incomplete IPO schedule fields.".into());
    };
    if !DIGITS14.is_match(receipt_no) || !DIGITS8.is_match(corp_code) || company.trim().is_empty() {
        return Err("OpenDART returned incomplete IPO schedule fields.".into());
    }
    let Some((start, end)) = parse_date_range(record.get("sbd"), "sbd")? else { return Ok(None) };
    if start > end {
        return Err("OpenDART returned an invalid subscription period.".into());
    }
    if end < today {
        return Ok(None);
    }
    Ok(Some(IpoSchedule {
        receipt_no: receipt_no.to_string(),
        corp_code: corp_code.to_string(),
        company_name: company.trim().to_string(),
        subscription_start: start,
        subscription_end: end,
        payment_date: parse_date_range(record.get("pymd"), "pymd")?.map(|d| d.0),
        announcement_date: parse_date_range(record.get("sband"), "sband")?.map(|d| d.0),
        allotment_date: parse_date_range(record.get("asand"), "asand")?.map(|d| d.0),
        details: Value::Object(Map::new()),
    }))
}

/// Group rows of one filing, each as {our key: trimmed text} for the fields named.
fn group_rows(payload: &Map<String, Value>, title: &str, receipt_no: &str, fields: &[(&str, &str)]) -> Vec<Value> {
    let Some(groups) = payload.get("group").and_then(|g| g.as_array()) else { return Vec::new() };
    let Some(rows) = groups
        .iter()
        .find(|g| g.get("title").and_then(|t| t.as_str()) == Some(title))
        .and_then(|g| g.get("list"))
        .and_then(|l| l.as_array())
    else {
        return Vec::new();
    };
    rows.iter()
        .filter(|r| r.get("rcept_no").and_then(|v| v.as_str()) == Some(receipt_no))
        .map(|r| {
            let mut out = Map::new();
            for (key, field) in fields {
                let text = r.get(*field).and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
                out.insert(key.to_string(), Value::String(text.chars().take(200).collect()));
            }
            Value::Object(out)
        })
        .collect()
}

/// Offer details of one filing from the estkRs groups: securities (price,
/// shares, total), underwriters, use of funds and selling shareholders.
pub fn parse_details(payload: &Map<String, Value>, receipt_no: &str) -> Value {
    let market = group_rows(payload, "일반사항", receipt_no, &[("corp_cls", "corp_cls")]);
    serde_json::json!({
        "corp_cls": market.first().and_then(|m| m.get("corp_cls")).cloned().unwrap_or(Value::String(String::new())),
        "securities": group_rows(payload, "증권의종류", receipt_no, &[
            ("kind", "stksen"), ("count", "stkcnt"), ("face_value", "fv"), ("price", "slprc"), ("total", "slta"), ("method", "slmthn"),
        ]),
        "underwriters": group_rows(payload, "인수인정보", receipt_no, &[
            ("role", "actsen"), ("name", "actnmn"), ("count", "udtcnt"), ("amount", "udtamt"), ("fee", "udtprc"), ("method", "udtmth"),
        ]),
        "fund_usage": group_rows(payload, "자금의사용목적", receipt_no, &[("purpose", "se"), ("amount", "amt")]),
        "sellers": group_rows(payload, "매출인에관한사항", receipt_no, &[
            ("holder", "hdr"), ("relation", "rl_cmp"), ("before", "bfsl_hdstk"), ("sold", "slstk"), ("after", "atsl_hdstk"),
        ]),
    })
}

fn short(value: &str) -> String {
    value.chars().take(80).collect()
}

pub fn parse_date_range(value: Option<&Value>, field: &str) -> R<Option<(NaiveDate, NaiveDate)>> {
    let value = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(s)) => s,
        Some(other) => return Err(format!("OpenDART returned an invalid {field} date: {other}.")),
    };
    if value.trim().is_empty() || value.trim() == "-" {
        return Ok(None);
    }
    let mut dates = Vec::new();
    for caps in DATE_PATTERN.captures_iter(value) {
        let caps = caps.map_err(|_| format!("OpenDART returned an invalid {field} date: {:?}.", short(value)))?;
        let pick =
            |a: &str, b: &str, c: &str| caps.name(a).or(caps.name(b)).or(caps.name(c)).map(|m| m.as_str().to_string()).unwrap_or_default();
        let year: i32 = caps.name("year").unwrap().as_str().parse().unwrap();
        let month: u32 = pick("month_sep", "month_ko", "month_compact").parse().unwrap_or(0);
        let day: u32 = pick("day_sep", "day_ko", "day_compact").parse().unwrap_or(0);
        let date = NaiveDate::from_ymd_opt(year, month, day)
            .ok_or_else(|| format!("OpenDART returned an invalid {field} date: {:?}.", short(value)))?;
        dates.push(date);
    }
    match dates.len() {
        0 => Err(format!("OpenDART returned an invalid {field} date: {:?}.", short(value))),
        1 => Ok(Some((dates[0], dates[0]))),
        _ => Ok(Some((dates[0], *dates.last().unwrap()))),
    }
}

/// sync_finance_calendar: upsert the offerings found in the last 90 days of
/// filings. Offerings whose subscription has ended stay stored (each has its
/// own page); an amended filing replaces the company's earlier one.
pub async fn sync(db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    sync_from(API, db, http, api_key).await
}

pub async fn sync_from(base: &str, db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    if api_key.is_empty() {
        anyhow::bail!("DART_API_KEY is not configured.");
    }
    let dart = Dart { base, http, api_key };
    let today = crate::util::today_kst();
    let start_date = today - chrono::Duration::days(FILING_LOOKBACK_DAYS - 1);
    let filings = fetch_equity_filings(&dart, start_date, today).await.map_err(anyhow::Error::msg)?;
    let (schedules, mut problems) = fetch_ipo_schedules(&dart, &filings, start_date, today).await;
    let mut tx = db.begin().await?;
    for s in &schedules {
        // Amendments (정정) get a newer receipt number for the same offering.
        sqlx::query("DELETE FROM projects_ipoevent WHERE corp_code = $1 AND receipt_no < $2 AND subscription_end >= $3")
            .bind(&s.corp_code)
            .bind(&s.receipt_no)
            .bind(s.subscription_start - chrono::Duration::days(120))
            .execute(&mut *tx)
            .await?;
        let corp_cls = s.details.get("corp_cls").and_then(|v| v.as_str()).unwrap_or("").chars().take(1).collect::<String>();
        sqlx::query(
            "INSERT INTO projects_ipoevent (receipt_no, corp_code, company_name, subscription_start, subscription_end,
             payment_date, announcement_date, allotment_date, updated_at, corp_cls, details)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8, now(), $9, $10::jsonb)
             ON CONFLICT (receipt_no) DO UPDATE SET company_name = EXCLUDED.company_name,
               subscription_start = EXCLUDED.subscription_start, subscription_end = EXCLUDED.subscription_end,
               payment_date = EXCLUDED.payment_date, announcement_date = EXCLUDED.announcement_date,
               allotment_date = EXCLUDED.allotment_date, updated_at = now(), corp_cls = EXCLUDED.corp_cls, details = EXCLUDED.details",
        )
        .bind(&s.receipt_no)
        .bind(&s.corp_code)
        .bind(&s.company_name)
        .bind(s.subscription_start)
        .bind(s.subscription_end)
        .bind(s.payment_date)
        .bind(s.announcement_date)
        .bind(s.allotment_date)
        .bind(corp_cls)
        .bind(s.details.to_string())
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO projects_financecalendarsync (id, last_synced_at) VALUES (1, now())
         ON CONFLICT (id) DO UPDATE SET last_synced_at = EXCLUDED.last_synced_at",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    println!("Saved {} upcoming IPO schedule(s).", schedules.len());
    problems.extend(sync_outcomes(db, &dart, &filings, start_date).await?);
    if !problems.is_empty() {
        anyhow::bail!("IPO schedule sync failed for {}", problems.join("; "));
    }
    Ok(())
}

/// Withdrawals, final prices and results of the stored offerings. A filing is
/// read once, whether or not its figures can be used: one that can't fails
/// this run, so it shows in the job history, and the page falls back to what
/// the structured data says.
async fn sync_outcomes(db: &PgPool, dart: &Dart<'_>, filings: &[Filing], since: NaiveDate) -> anyhow::Result<Vec<String>> {
    let offerings: Vec<Stored> = sqlx::query_as(
        "SELECT receipt_no, corp_code, company_name, subscription_start, subscription_end,
                terms_receipt, coalesce((terms->>'parser')::bigint, 0) AS terms_parser,
                result_receipt, coalesce((result->>'parser')::bigint, 0) AS result_parser,
                details->'securities'->0->>'price' AS low
         FROM projects_ipoevent WHERE subscription_end >= $1 ORDER BY subscription_start, receipt_no",
    )
    .bind(since)
    .fetch_all(db)
    .await?;
    let mut problems = Vec::new();
    let mut outage = Outage::default();
    for offering in &offerings {
        let found = outcome(filings, offering);
        if let Some(day) = found.withdrawn.and_then(Filing::filed_on) {
            sqlx::query("UPDATE projects_ipoevent SET withdrawn_on = $2, updated_at = now() WHERE receipt_no = $1 AND withdrawn_on IS DISTINCT FROM $2")
                .bind(&offering.receipt_no)
                .bind(day)
                .execute(db)
                .await?;
        }

        let source = found.final_terms.map_or(&offering.receipt_no, |f| &f.receipt_no);
        // The final filing ages out of the list before the offering does.
        let known = found.final_terms.is_none() && offering.terms_receipt > offering.receipt_no;
        if !known && (*source != offering.terms_receipt || offering.terms_parser < PARSER) {
            let low = offering.low.as_deref().and_then(|p| p.replace(',', "").parse().ok());
            let read = dart.document(source).await;
            outage.note(read.as_ref().err().map(String::as_str));
            match read {
                Ok(text) => {
                    let terms = dart_filing::parse_terms(&text, low);
                    if terms.is_none() {
                        problems.push(format!("{} {source}: no price table", offering.company_name));
                    }
                    let mut terms = terms.unwrap_or_else(|| Value::Object(Map::new()));
                    terms["final"] = Value::Bool(found.final_terms.is_some());
                    store(db, "terms", &offering.receipt_no, source, terms).await?;
                }
                Err(e) => problems.push(format!("{} {source}: {e}", offering.company_name)),
            }
        }

        if let Some(report) = found.result.filter(|f| f.receipt_no != offering.result_receipt || offering.result_parser < PARSER) {
            let read = dart.document(&report.receipt_no).await;
            outage.note(read.as_ref().err().map(String::as_str));
            match read {
                Ok(text) => {
                    let result = dart_filing::parse_result(&text);
                    if result.is_none() {
                        problems.push(format!("{} {}: no subscription table", offering.company_name, report.receipt_no));
                    }
                    store(db, "result", &offering.receipt_no, &report.receipt_no, result.unwrap_or_else(|| Value::Object(Map::new())))
                        .await?;
                }
                Err(e) => problems.push(format!("{} {}: {e}", offering.company_name, report.receipt_no)),
            }
        }
        if outage.is_down() {
            problems.push("OpenDART is down; the rest was not tried".into());
            break;
        }
    }
    Ok(problems)
}

async fn store(db: &PgPool, column: &str, receipt_no: &str, source: &str, mut value: Value) -> anyhow::Result<()> {
    value["parser"] = PARSER.into();
    let update = match column {
        "terms" => "UPDATE projects_ipoevent SET terms_receipt = $2, terms = $3::jsonb, updated_at = now() WHERE receipt_no = $1",
        _ => "UPDATE projects_ipoevent SET result_receipt = $2, result = $3::jsonb, updated_at = now() WHERE receipt_no = $1",
    };
    sqlx::query(update).bind(receipt_no).bind(source).bind(value.to_string()).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn parses_korean_and_separated_dates() {
        let v = json!("2026년 12월 08일 ~ 2026년 12월 09일");
        assert_eq!(parse_date_range(Some(&v), "sbd").unwrap(), Some((d(2026, 12, 8), d(2026, 12, 9))));
        let v = json!("2026.12.08 ~ 2026.12.09");
        assert_eq!(parse_date_range(Some(&v), "sbd").unwrap(), Some((d(2026, 12, 8), d(2026, 12, 9))));
        let v = json!("20261211");
        assert_eq!(parse_date_range(Some(&v), "pymd").unwrap(), Some((d(2026, 12, 11), d(2026, 12, 11))));
        assert_eq!(parse_date_range(Some(&json!("-")), "pymd").unwrap(), None);
        assert!(parse_date_range(Some(&json!("미정")), "sbd").is_err());
        // Digits glued to a longer number are not a date.
        assert!(parse_date_range(Some(&json!("120261211")), "sbd").is_err());
    }

    #[test]
    fn reads_offer_details_of_one_filing() {
        let payload = json!({"status": "000", "group": [
            {"title": "일반사항", "list": [{"rcept_no": "20261201000001", "corp_cls": "E"}]},
            {"title": "증권의종류", "list": [
                {"rcept_no": "20261201000001", "stksen": "기명식보통주", "stkcnt": "1,000,000", "fv": "500", "slprc": "15,000", "slta": "15,000,000,000", "slmthn": "일반공모"},
                {"rcept_no": "20261101000009", "stksen": "old", "stkcnt": "1", "fv": "1", "slprc": "1", "slta": "1", "slmthn": "x"}
            ]},
            {"title": "인수인정보", "list": [{"rcept_no": "20261201000001", "actsen": "대표", "actnmn": " 한국투자증권 ", "stksen": "기명식보통주", "udtcnt": "700,000", "udtamt": "10,500,000,000", "udtprc": "0.8%", "udtmth": "총액인수"}]}
        ]});
        let d = parse_details(payload.as_object().unwrap(), "20261201000001");
        assert_eq!(d["corp_cls"], "E");
        assert_eq!(d["securities"].as_array().unwrap().len(), 1);
        assert_eq!(d["securities"][0]["price"], "15,000");
        assert_eq!(d["underwriters"][0]["name"], "한국투자증권");
        assert!(d["fund_usage"].as_array().unwrap().is_empty());
    }

    #[test]
    fn picks_the_filings_that_decide_an_offering() {
        let payload = |rows: Value| filing_rows(json!({"list": rows}).as_object().unwrap());
        let row =
            |no: &str, class: &str, name: &str| json!({"rcept_no": no, "corp_code": "01135039", "corp_cls": class, "report_nm": name});
        let filings = payload(json!([
            row("20261216000247", "K", "증권발행실적보고서"),
            row("20261210000521", "K", "[발행조건확정]증권신고서(지분증권) "),
            row("20261201000242", "E", "[기재정정]증권신고서(지분증권)"),
            row("20261105000001", "E", "철회신고서"),
        ]))
        .unwrap();
        assert_eq!(filings.iter().filter(|f| f.unlisted).count(), 2);
        assert!(payload(json!([{"corp_code": "01135039", "corp_cls": "E"}])).is_err());
        let mut offering = Stored {
            receipt_no: "20261201000242".into(),
            corp_code: "01135039".into(),
            company_name: "데스틴파워".into(),
            subscription_start: d(2026, 12, 11),
            subscription_end: d(2026, 12, 14),
            terms_receipt: String::new(),
            terms_parser: 0,
            result_receipt: String::new(),
            result_parser: 0,
            low: Some("8000".into()),
        };
        let found = outcome(&filings, &offering);
        assert_eq!(found.withdrawn, None, "withdrawn before this version was filed");
        assert_eq!(found.final_terms.unwrap().receipt_no, "20261210000521");
        assert_eq!(found.result.unwrap().receipt_no, "20261216000247");
        offering.receipt_no = "20261028000434".into();
        assert_eq!(outcome(&filings, &offering).withdrawn.unwrap().filed_on(), Some(d(2026, 11, 5)));
        offering.corp_code = "00000001".into();
        assert_eq!(outcome(&filings, &offering), Outcome::default());
    }

    #[test]
    fn skips_expired_schedules() {
        let record = json!({"rcept_no": "20261201000001", "corp_code": "01234567", "corp_name": "테스트",
            "sbd": "2026.11.01 ~ 2026.11.02", "pymd": "-", "sband": "", "asand": null});
        assert_eq!(parse_schedule(&record, d(2026, 12, 6)).unwrap(), None);
        let record = json!({"rcept_no": "20261201000001", "corp_code": "01234567", "corp_name": " 테스트 ",
            "sbd": "2026.12.08 ~ 2026.12.09", "pymd": "2026.12.11", "sband": "", "asand": "2026.12.10"});
        let s = parse_schedule(&record, d(2026, 12, 6)).unwrap().unwrap();
        assert_eq!(s.company_name, "테스트");
        assert_eq!(s.payment_date, Some(d(2026, 12, 11)));
        assert_eq!(s.allotment_date, Some(d(2026, 12, 10)));
        assert_eq!(s.announcement_date, None);
    }
}
