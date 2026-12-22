//! Daily job: upcoming IPO subscription schedules from OpenDART
//! (port of projects/dart_calendar.py and sync_finance_calendar).

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use chrono::NaiveDate;
use fancy_regex::Regex;
use serde_json::{Map, Value};
use sqlx::PgPool;

use super::{Outage, get_json};

const DART_LIST_API_URL: &str = "https://opendart.fss.or.kr/api/list.json";
const DART_EQUITY_REPORT_API_URL: &str = "https://opendart.fss.or.kr/api/estkRs.json";
const FILING_LOOKBACK_DAYS: i64 = 90;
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

type R<T> = Result<T, String>;

fn check_status(payload: &Map<String, Value>) -> R<()> {
    match payload.get("status").and_then(|s| s.as_str()) {
        Some("000") => Ok(()),
        _ => Err("OpenDART rejected the calendar request.".into()),
    }
}

/// Upcoming offerings, and what went wrong for single companies: one odd
/// filing must not hold back everyone else's schedule until it ages out.
async fn fetch_ipo_schedules(http: &reqwest::Client, api_key: &str, end_date: NaiveDate) -> R<(Vec<IpoSchedule>, Vec<String>)> {
    if api_key.is_empty() {
        return Err("DART_API_KEY is not configured.".into());
    }
    let start_date = end_date - chrono::Duration::days(FILING_LOOKBACK_DAYS - 1);
    let filings = fetch_equity_filings(http, api_key, start_date, end_date).await?;
    let mut seen = HashSet::new();
    let corp_codes: Vec<String> = filings.into_iter().filter(|c| seen.insert(c.clone())).collect();

    let mut schedules: BTreeMap<String, IpoSchedule> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut problems = Vec::new();
    let mut outage = Outage::default();
    for corp_code in corp_codes {
        let found = company_schedules(http, api_key, &corp_code, start_date, end_date).await;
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
    Ok((order.into_iter().filter_map(|k| schedules.remove(&k)).collect(), problems))
}

/// Offerings of one company still open or ahead on `end_date`.
async fn company_schedules(
    http: &reqwest::Client,
    api_key: &str,
    corp_code: &str,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> R<Vec<IpoSchedule>> {
    let params = [
        ("crtfc_key", api_key.to_string()),
        ("corp_code", corp_code.to_string()),
        ("bgn_de", start_date.format("%Y%m%d").to_string()),
        ("end_de", end_date.format("%Y%m%d").to_string()),
    ];
    let payload = get_json(http, DART_EQUITY_REPORT_API_URL, &params, "OpenDART").await?;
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

async fn fetch_equity_filings(http: &reqwest::Client, api_key: &str, start: NaiveDate, end: NaiveDate) -> R<Vec<String>> {
    let params = |page: i64| {
        vec![
            ("crtfc_key", api_key.to_string()),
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
    let first = get_json(http, DART_LIST_API_URL, &params(1), "OpenDART").await?;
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
        let payload = get_json(http, DART_LIST_API_URL, &params(page), "OpenDART").await?;
        check_status(&payload)?;
        filings.extend(filing_rows(&payload)?);
    }
    Ok(filings)
}

fn filing_rows(payload: &Map<String, Value>) -> R<Vec<String>> {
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
        if class == "E" {
            out.push(corp_code.to_string());
        }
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
    let (schedules, problems) = fetch_ipo_schedules(http, api_key, crate::util::today_kst()).await.map_err(anyhow::Error::msg)?;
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
    if !problems.is_empty() {
        anyhow::bail!("IPO schedule sync failed for {}", problems.join("; "));
    }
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
