//! 아파트 실거래가 job: 국토교통부 아파트 매매 실거래가 (공공데이터포털,
//! free to reuse) per 시군구 and month into `projects_apttrade`, with
//! monthly statistics in `projects_apttrade_month` for the hub page.
//!
//! Every run re-reads the last three months for every district (deals are
//! reported up to 30 days late and can be cancelled later), then backfills
//! older months, newest first, within a call budget, keeping two years.
//! The 시군구 list comes from the 행정안전부 법정동코드 API once a week
//! (seeded by the migration, so pages work before that).
//!
//! Calls are spaced out (the portal answers HTTP 429 to bursts), a run stops
//! at the first call still rate limited after a minute of retries, and an
//! advisory lock keeps a manual run and the scheduler from overlapping.

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::applyhome::service_key;
use super::{RETRY, Retry, send_with_retry};

const TRADE_URL: &str = "https://apis.data.go.kr/1613000/RTMSDataSvcAptTradeDev/getRTMSDataSvcAptTradeDev";
const REGION_URL: &str = "https://apis.data.go.kr/1741000/StanReginCd/getStanReginCdList";
const ROWS: usize = 1000;
/// API calls per run (the portal allows 10,000 a day per API by default).
const CALL_BUDGET: usize = 2500;
/// Months kept, the current one included.
pub const MONTHS: u32 = 24;
/// Months re-read on every run, the current one included.
const REFRESH_MONTHS: u32 = 3;
/// Stop after this many failed calls in a row (key not approved, outage).
pub(crate) const MAX_FAILURES_IN_ROW: usize = 5;
/// Pause after every trade call. The portal answers HTTP 429 when calls
/// come back to back, so a run of 2,500 calls takes about an hour.
pub(crate) const CALL_GAP: std::time::Duration = std::time::Duration::from_millis(1200);
/// A 429 needs a longer cool-down than the shared 2/4/8 s retry gives.
pub(crate) const TRADE_RETRY: Retry =
    Retry { attempts: 4, base: std::time::Duration::from_secs(15), max_wait: std::time::Duration::from_secs(60) };
/// Advisory lock id, so a manual run and the scheduler never call at once.
const LOCK_ID: i64 = 0x4150_5454_5244; // "APTTRD"

/// One deal as stored.
#[derive(Debug, PartialEq)]
pub struct Trade {
    pub deal_date: NaiveDate,
    pub apt_name: String,
    pub dong: String,
    pub jibun: String,
    pub area: Decimal,
    pub floor: Option<i16>,
    /// 만원
    pub price: i32,
    pub build_year: Option<i16>,
    pub cancelled: bool,
    pub direct: bool,
}

/// Text of `<tag>…</tag>` inside `xml`, entities decoded.
pub(crate) fn tag<'a>(xml: &'a str, name: &str) -> Option<std::borrow::Cow<'a, str>> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{name}>"))? + start;
    Some(html_escape::decode_html_entities(xml[start..end].trim()))
}

/// Every `<item>…</item>` block.
pub(crate) fn items(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<item>") {
        let Some(len) = rest[start..].find("</item>") else { break };
        out.push(&rest[start + 6..start + len]);
        rest = &rest[start + len + 7..];
    }
    out
}

pub(crate) fn int(text: &str) -> Option<i64> {
    let digits: String = text.chars().filter(|c| c.is_ascii_digit() || *c == '-').collect();
    digits.parse().ok()
}

pub fn parse_trade(item: &str) -> Option<Trade> {
    let get = |name: &str| tag(item, name).map(|v| v.into_owned()).unwrap_or_default();
    let deal_date = NaiveDate::from_ymd_opt(int(&get("dealYear"))? as i32, int(&get("dealMonth"))? as u32, int(&get("dealDay"))? as u32)?;
    let price = i32::try_from(int(&get("dealAmount"))?).ok().filter(|p| *p > 0)?;
    let area: Decimal = get("excluUseAr").parse().ok()?;
    let apt_name = get("aptNm");
    if apt_name.is_empty() {
        return None;
    }
    Some(Trade {
        deal_date,
        apt_name: crate::util::truncate_chars(&apt_name, 200),
        dong: crate::util::truncate_chars(&get("umdNm"), 60),
        jibun: crate::util::truncate_chars(&get("jibun"), 40),
        area: area.round_dp(2),
        floor: int(&get("floor")).and_then(|f| i16::try_from(f).ok()),
        build_year: int(&get("buildYear")).and_then(|y| i16::try_from(y).ok()).filter(|y| *y > 1900),
        cancelled: get("cdealType").eq_ignore_ascii_case("O"),
        direct: get("dealingGbn").contains("직거래"),
        price,
    })
}

/// Deals and the total count in one answer, or the API's error code.
pub fn parse_page(xml: &str) -> Result<(Vec<Trade>, usize), String> {
    let code = tag(xml, "resultCode").or_else(|| tag(xml, "returnReasonCode")).map(|c| c.into_owned()).unwrap_or_default();
    if !matches!(code.as_str(), "00" | "000") {
        let auth = tag(xml, "returnAuthMsg").map(|c| c.into_owned()).unwrap_or_default();
        let safe = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect::<String>();
        return Err(format!("실거래가 API returned status {} {}", safe(&code), safe(&auth)).trim().to_string());
    }
    let total = tag(xml, "totalCount").and_then(|t| t.parse().ok()).unwrap_or(0);
    Ok((items(xml).into_iter().filter_map(parse_trade).collect(), total))
}

/// First day of the month `back` months before `day`'s month.
pub fn month_start(day: NaiveDate, back: u32) -> NaiveDate {
    let index = day.year() * 12 + day.month0() as i32 - back as i32;
    NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1).unwrap()
}

/// Median of sorted values.
pub(crate) fn median(sorted: &[f64]) -> Option<f64> {
    let n = sorted.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(sorted[n / 2]),
        _ => Some((sorted[n / 2 - 1] + sorted[n / 2]) / 2.0),
    }
}

/// Count, median price and median price per 3.3㎡ of uncancelled deals.
pub fn month_stats(trades: &[&Trade]) -> (i32, Option<i32>, Option<i32>) {
    let live: Vec<&Trade> = trades.iter().copied().filter(|t| !t.cancelled).collect();
    let mut prices: Vec<f64> = live.iter().map(|t| t.price as f64).collect();
    prices.sort_by(f64::total_cmp);
    let mut per_pyeong: Vec<f64> = live
        .iter()
        .filter_map(|t| t.area.to_string().parse::<f64>().ok().filter(|a| *a > 0.0).map(|a| t.price as f64 / (a / 3.3058)))
        .collect();
    per_pyeong.sort_by(f64::total_cmp);
    (live.len() as i32, median(&prices).map(|v| v.round() as i32), median(&per_pyeong).map(|v| v.round() as i32))
}

pub(crate) async fn get_text(
    http: &reqwest::Client,
    url: &str,
    params: &[(&str, String)],
    source: &str,
    retry: Retry,
) -> Result<String, String> {
    let response = send_with_retry(|| http.get(url).query(params), source, retry).await?;
    response.text().await.map_err(|_| format!("{source} returned an unreadable answer."))
}

async fn fetch_month(http: &reqwest::Client, key: &str, region: &str, month: NaiveDate) -> Result<Vec<Trade>, String> {
    let mut trades = Vec::new();
    for page in 1..=20 {
        let params = [
            ("serviceKey", key.to_string()),
            ("LAWD_CD", region.to_string()),
            ("DEAL_YMD", month.format("%Y%m").to_string()),
            ("pageNo", page.to_string()),
            ("numOfRows", ROWS.to_string()),
        ];
        let xml = get_text(http, TRADE_URL, &params, "실거래가 API", TRADE_RETRY).await;
        tokio::time::sleep(CALL_GAP).await;
        let xml = xml?;
        let (mut rows, total) = parse_page(&xml)?;
        let got = rows.len();
        trades.append(&mut rows);
        if got == 0 || page * ROWS >= total {
            break;
        }
    }
    Ok(trades)
}

/// Replace one district-month with what the API returned now.
async fn save_month(db: &PgPool, region: &str, month: NaiveDate, trades: &[Trade]) -> anyhow::Result<()> {
    let next = month_start(month + Duration::days(40), 0);
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM projects_apttrade WHERE region_code = $1 AND deal_date >= $2 AND deal_date < $3")
        .bind(region)
        .bind(month)
        .bind(next)
        .execute(&mut *tx)
        .await?;
    let trades: Vec<&Trade> = trades.iter().filter(|t| t.deal_date >= month && t.deal_date < next).collect();
    if !trades.is_empty() {
        sqlx::query(
            "INSERT INTO projects_apttrade (region_code, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct)
             SELECT $1, d, n, g, j, a, f, p, y, c, r
             FROM UNNEST($2::date[], $3::text[], $4::text[], $5::text[], $6::numeric[], $7::int2[], $8::int4[], $9::int2[], $10::bool[], $11::bool[])
               AS t(d, n, g, j, a, f, p, y, c, r)",
        )
        .bind(region)
        .bind(trades.iter().map(|t| t.deal_date).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.apt_name.clone()).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.dong.clone()).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.jibun.clone()).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.area).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.floor).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.price).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.build_year).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.cancelled).collect::<Vec<_>>())
        .bind(trades.iter().map(|t| t.direct).collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?;
    }
    let (count, median_price, median_pyeong) = month_stats(&trades);
    sqlx::query(
        "INSERT INTO projects_apttrade_month (region_code, deal_month, trades, median_price, median_pyeong_price, fetched_at)
         VALUES ($1, $2, $3, $4, $5, now())
         ON CONFLICT (region_code, deal_month) DO UPDATE SET trades = EXCLUDED.trades, median_price = EXCLUDED.median_price,
           median_pyeong_price = EXCLUDED.median_pyeong_price, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(region)
    .bind(month)
    .bind(count)
    .bind(median_price)
    .bind(median_pyeong)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// 시군구 rows (code, 시도, name) from a 법정동코드 answer: 시군구-level rows
/// only, and a city that has 구 is replaced by its 구 (e.g. 수원시 by
/// 수원시 장안구), as the trade API expects.
pub fn parse_regions(payload: &Value) -> Vec<(String, String, String)> {
    fn rows(v: &Value, out: &mut Vec<Value>) {
        match v {
            Value::Object(map) => {
                for (k, child) in map {
                    if k == "row" {
                        if let Some(list) = child.as_array() {
                            out.extend(list.iter().cloned());
                        }
                    } else {
                        rows(child, out);
                    }
                }
            }
            Value::Array(list) => list.iter().for_each(|c| rows(c, out)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    rows(payload, &mut all);
    let text = |r: &Value, k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let mut list: Vec<(String, String, String)> = all
        .iter()
        .filter(|r| text(r, "sgg_cd") != "000" && text(r, "umd_cd") == "000" && matches!(text(r, "ri_cd").as_str(), "00" | ""))
        .filter_map(|r| {
            let code: String = text(r, "region_cd").chars().take(5).collect();
            let full = text(r, "locatadd_nm");
            let (sido, name) = full.split_once(' ')?;
            (code.len() == 5 && code.chars().all(|c| c.is_ascii_digit())).then(|| (code, sido.to_string(), name.trim().to_string()))
        })
        .collect();
    list.sort();
    list.dedup_by(|a, b| a.0 == b.0);
    let codes: Vec<String> = list.iter().map(|r| r.0.clone()).collect();
    list.retain(|(code, _, _)| !(code.ends_with('0') && codes.iter().any(|c| c != code && c[..4] == code[..4])));
    list
}

/// Number of rows in a 법정동코드 answer (all levels).
fn count_rows(v: &Value) -> usize {
    match v {
        Value::Object(map) => {
            map.iter().map(|(k, c)| if k == "row" { c.as_array().map(Vec::len).unwrap_or(0) } else { count_rows(c) }).sum()
        }
        Value::Array(list) => list.iter().map(count_rows).sum(),
        _ => 0,
    }
}

/// Refresh the 시군구 list at most weekly. Failures are logged only: the
/// seeded list keeps the pages working.
pub(crate) async fn refresh_regions(db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    let (fresh,): (bool,) =
        sqlx::query_as("SELECT coalesce(max(updated_at) > now() - interval '7 days', false) FROM projects_region").fetch_one(db).await?;
    if fresh {
        return Ok(());
    }
    let mut regions = Vec::new();
    for page in 1..=30 {
        let params = [
            ("serviceKey", key.to_string()),
            ("type", "json".to_string()),
            ("pageNo", page.to_string()),
            ("numOfRows", "1000".to_string()),
        ];
        let body = match get_text(http, REGION_URL, &params, "법정동코드 API", RETRY).await {
            Ok(body) => body,
            Err(e) => {
                eprintln!("Region list refresh skipped: {e}");
                return Ok(());
            }
        };
        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
            eprintln!("Region list refresh skipped: 법정동코드 API returned non-JSON.");
            return Ok(());
        };
        let page_rows = count_rows(&payload);
        regions.extend(parse_regions(&payload));
        if page_rows < 1000 {
            break;
        }
    }
    // The page-wise filter cannot see a city's 구 on another page; redo it.
    let whole = serde_json::json!({"row": regions.iter().map(|(c, s, n)| serde_json::json!({
        "region_cd": format!("{c}00000"), "sgg_cd": &c[2..], "umd_cd": "000", "ri_cd": "00", "locatadd_nm": format!("{s} {n}")
    })).collect::<Vec<_>>()});
    let regions = parse_regions(&whole);
    if regions.len() < 200 {
        eprintln!("Region list refresh skipped: only {} 시군구 found.", regions.len());
        return Ok(());
    }
    let was_active: Vec<(String, String, String)> =
        sqlx::query_as("SELECT code, sido, name FROM projects_region WHERE active ORDER BY code").fetch_all(db).await?;
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE projects_region SET active = false").execute(&mut *tx).await?;
    for (code, sido, name) in &regions {
        sqlx::query(
            "INSERT INTO projects_region (code, sido, name, active, updated_at) VALUES ($1, $2, $3, true, now())
             ON CONFLICT (code) DO UPDATE SET sido = EXCLUDED.sido, name = EXCLUDED.name, active = true, updated_at = now()",
        )
        .bind(code)
        .bind(sido)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE projects_region SET updated_at = now()").execute(&mut *tx).await?;
    tx.commit().await?;
    println!("Refreshed {} 시군구 from the 법정동코드 API.", regions.len());
    for line in retired_report(&was_active, &regions) {
        println!("{line}");
    }
    Ok(())
}

/// One line per district that left the 법정동코드 list in a refresh, saying
/// where its pages now point (`realestate::REGION_SUCCESSORS`), so a new
/// 행정구역 change shows up in the job log.
pub fn retired_report(was_active: &[(String, String, String)], now: &[(String, String, String)]) -> Vec<String> {
    was_active
        .iter()
        .filter(|(code, _, _)| !now.iter().any(|r| r.0 == *code))
        .map(|(code, sido, name)| match crate::handlers::realestate::successors(code) {
            [] => format!(
                "Retired 시군구 {code} {sido} {name}: no successor in REGION_SUCCESSORS; add one so its page points to the new district."
            ),
            new => format!("Retired 시군구 {code} {sido} {name} -> {}", new.join(", ")),
        })
        .collect()
}

/// (region, month) pairs to fetch this run: the recent months everywhere,
/// then missing older months, newest first, up to the budget.
pub fn plan(regions: &[String], fetched: &[(String, NaiveDate)], today: NaiveDate, budget: usize) -> Vec<(String, NaiveDate)> {
    plan_months(regions, fetched, today, budget, REFRESH_MONTHS, MONTHS)
}

/// [`plan`] with the refresh window and the months kept as arguments.
pub fn plan_months(
    regions: &[String],
    fetched: &[(String, NaiveDate)],
    today: NaiveDate,
    budget: usize,
    refresh: u32,
    months: u32,
) -> Vec<(String, NaiveDate)> {
    let mut out = Vec::new();
    for back in 0..refresh {
        for r in regions {
            out.push((r.clone(), month_start(today, back)));
        }
    }
    'backfill: for back in refresh..months {
        let month = month_start(today, back);
        for r in regions {
            if out.len() >= budget {
                break 'backfill;
            }
            if !fetched.iter().any(|(fr, fm)| fr == r && *fm == month) {
                out.push((r.clone(), month));
            }
        }
    }
    out.truncate(budget);
    out
}

/// sync_apt_trades.
pub async fn sync(db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    if api_key.is_empty() {
        anyhow::bail!("Missing required environment variable: DATA_GO_KR_API_KEY");
    }
    // Held on its own connection for the whole run; released when it closes.
    let mut lock = db.acquire().await?;
    let (locked,): (bool,) = sqlx::query_as("SELECT pg_try_advisory_lock($1)").bind(LOCK_ID).fetch_one(&mut *lock).await?;
    if !locked {
        println!("Another sync_apt_trades run is in progress; skipping.");
        return Ok(());
    }
    let result = sync_locked(db, http, api_key).await;
    sqlx::query("SELECT pg_advisory_unlock($1)").bind(LOCK_ID).execute(&mut *lock).await?;
    result
}

async fn sync_locked(db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    let key = service_key(api_key);
    refresh_regions(db, http, &key).await?;
    let today = crate::util::today_kst();
    let oldest = month_start(today, MONTHS - 1);
    let regions: Vec<(String,)> = sqlx::query_as("SELECT code FROM projects_region WHERE active ORDER BY code").fetch_all(db).await?;
    let regions: Vec<String> = regions.into_iter().map(|r| r.0).collect();
    let fetched: Vec<(String, NaiveDate)> =
        sqlx::query_as("SELECT region_code, deal_month FROM projects_apttrade_month WHERE deal_month >= $1")
            .bind(oldest)
            .fetch_all(db)
            .await?;
    let mut saved_months = 0;
    let mut saved_trades = 0;
    let mut failures_in_row = 0;
    let mut failures = Vec::new();
    for (region, month) in plan(&regions, &fetched, today, CALL_BUDGET) {
        match fetch_month(http, &key, &region, month).await {
            Ok(trades) => {
                failures_in_row = 0;
                save_month(db, &region, month, &trades).await?;
                saved_months += 1;
                saved_trades += trades.len();
            }
            Err(e) => {
                failures_in_row += 1;
                let rate_limited = e.contains("HTTP 429");
                failures.push(format!("{region} {}: {e}", month.format("%Y-%m")));
                // Still limited after a minute of cool-down: more calls only
                // spend the daily quota. The next run picks up from here.
                if rate_limited || failures_in_row >= MAX_FAILURES_IN_ROW {
                    break;
                }
            }
        }
    }
    sqlx::query("DELETE FROM projects_apttrade WHERE deal_date < $1").bind(oldest).execute(db).await?;
    sqlx::query("DELETE FROM projects_apttrade_month WHERE deal_month < $1").bind(oldest).execute(db).await?;
    println!("Saved {saved_trades} apartment trade(s) in {saved_months} district-month(s).");
    if !failures.is_empty() {
        let shown: Vec<&String> = failures.iter().take(5).collect();
        anyhow::bail!("Apartment trade sync failed for {} district-month(s): {:?}", failures.len(), shown);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><response><header><resultCode>000</resultCode><resultMsg>OK</resultMsg></header><body><items>
<item><aptDong> </aptDong><aptNm>래미안 &amp; 퍼스티지</aptNm><buildYear>2009</buildYear><cdealDay> </cdealDay><cdealType> </cdealType><dealAmount>   425,000</dealAmount><dealDay>3</dealDay><dealMonth>12</dealMonth><dealYear>2026</dealYear><dealingGbn>중개거래</dealingGbn><excluUseAr>84.93</excluUseAr><floor>12</floor><jibun>20-4</jibun><sggCd>11650</sggCd><umdNm>반포동</umdNm></item>
<item><aptNm>테스트</aptNm><buildYear>1988</buildYear><cdealType>O</cdealType><dealAmount>90,000</dealAmount><dealDay>15</dealDay><dealMonth>11</dealMonth><dealYear>2026</dealYear><dealingGbn>직거래</dealingGbn><excluUseAr>59.9</excluUseAr><floor>-1</floor><umdNm>잠원동</umdNm></item>
<item><aptNm></aptNm><dealAmount>1</dealAmount></item>
</items><numOfRows>1000</numOfRows><pageNo>1</pageNo><totalCount>2</totalCount></body></response>"#;

    #[test]
    fn parses_trades() {
        let (trades, total) = parse_page(SAMPLE).unwrap();
        assert_eq!(total, 2);
        assert_eq!(trades.len(), 2);
        let t = &trades[0];
        assert_eq!(t.apt_name, "래미안 & 퍼스티지");
        assert_eq!((t.price, t.floor, t.build_year, t.cancelled, t.direct), (425000, Some(12), Some(2009), false, false));
        assert_eq!(t.deal_date, NaiveDate::from_ymd_opt(2026, 12, 3).unwrap());
        assert_eq!(t.area.to_string(), "84.93");
        assert!(trades[1].cancelled && trades[1].direct && trades[1].floor == Some(-1));
        let err = parse_page("<OpenAPI_ServiceResponse><cmmMsgHeader><returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg><returnReasonCode>30</returnReasonCode></cmmMsgHeader></OpenAPI_ServiceResponse>").unwrap_err();
        assert_eq!(err, "실거래가 API returned status 30 SERVICE_KEY_IS_NOT_REGISTERED_ERROR");
    }

    #[test]
    fn months_and_stats() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        assert_eq!(month_start(d(2026, 12, 10), 0), d(2026, 12, 1));
        assert_eq!(month_start(d(2026, 2, 28), 2), d(2025, 12, 1));
        assert_eq!(month_start(d(2026, 12, 10), 23), d(2025, 1, 1));
        let (trades, _) = parse_page(SAMPLE).unwrap();
        // The cancelled deal is left out.
        let refs: Vec<&Trade> = trades.iter().collect();
        assert_eq!(month_stats(&refs), (1, Some(425000), Some(16543)));
    }

    #[test]
    fn plans_refresh_then_backfill() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let regions = vec!["11110".to_string(), "11140".to_string()];
        let fetched = vec![("11110".to_string(), month_start(today, 3))];
        let p = plan(&regions, &fetched, today, 8);
        assert_eq!(p.len(), 8);
        assert_eq!(p[0], ("11110".to_string(), month_start(today, 0)));
        assert_eq!(p[6], ("11140".to_string(), month_start(today, 3)));
        assert_eq!(p[7], ("11110".to_string(), month_start(today, 4)));
    }

    #[test]
    fn reports_retired_regions() {
        let r = |c: &str, s: &str, n: &str| (c.to_string(), s.to_string(), n.to_string());
        let before = vec![r("11680", "서울특별시", "강남구"), r("46150", "전라남도", "순천시"), r("99990", "가상도", "가상군")];
        let after = vec![r("11680", "서울특별시", "강남구"), r("12150", "전남광주통합특별시", "순천시")];
        let report = retired_report(&before, &after);
        assert_eq!(report.len(), 2);
        assert_eq!(report[0], "Retired 시군구 46150 전라남도 순천시 -> 12150");
        assert!(report[1].starts_with("Retired 시군구 99990") && report[1].contains("no successor"));
    }

    #[test]
    fn parses_region_codes() {
        let payload = json!({"StanReginCd": [{"head": [{"totalCount": 5}]}, {"row": [
            {"region_cd": "1100000000", "sgg_cd": "000", "umd_cd": "000", "ri_cd": "00", "locatadd_nm": "서울특별시"},
            {"region_cd": "1168000000", "sgg_cd": "680", "umd_cd": "000", "ri_cd": "00", "locatadd_nm": "서울특별시 강남구"},
            {"region_cd": "1168010100", "sgg_cd": "680", "umd_cd": "101", "ri_cd": "00", "locatadd_nm": "서울특별시 강남구 역삼동"},
            {"region_cd": "4111000000", "sgg_cd": "110", "umd_cd": "000", "ri_cd": "00", "locatadd_nm": "경기도 수원시"},
            {"region_cd": "4111100000", "sgg_cd": "111", "umd_cd": "000", "ri_cd": "00", "locatadd_nm": "경기도 수원시 장안구"}
        ]}]});
        assert_eq!(
            parse_regions(&payload),
            vec![
                ("11680".to_string(), "서울특별시".to_string(), "강남구".to_string()),
                ("41111".to_string(), "경기도".to_string(), "수원시 장안구".to_string()),
            ]
        );
    }
}
