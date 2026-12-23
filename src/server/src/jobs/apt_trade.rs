//! 아파트 실거래가 job: 국토교통부 아파트 매매 실거래가 (공공데이터포털,
//! free to reuse) per 시군구 and month into `projects_apttrade`, with
//! monthly statistics in `projects_apttrade_month` for the hub page.
//!
//! Every run re-reads the last three months for every district (deals are
//! reported up to 30 days late and can be cancelled later) and, in turn,
//! [`RECHECK`] older ones, because a deal can still be cancelled or corrected
//! months after it was signed. What is left of the call budget backfills
//! older months, newest first, back to the first one published
//! ([`HISTORY_FROM`]): the last [`MONTHS`] feed every page, the ones before
//! only the long-term prices of the 단지 pages, and are re-read far less
//! often.
//! The 시군구 list comes from the 행정안전부 법정동코드 API once a week
//! (seeded by the migration, so pages work before that).
//!
//! Calls are spaced out (the portal answers HTTP 429 to bursts), a run stops
//! at the first call still rate limited after a minute of retries, and a
//! retry after a failed or cut-off run continues where that run stopped.
//!
//! Most of what is re-read is already stored, so a month is compared with
//! the table and only the difference is written ([`diff`]). A deal that was
//! not there on the run before is dated with the day (`first_seen`). A month is only
//! saved when every row the API counted arrived ([`Answer::is_complete`]).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::{FromRow, PgPool, Row};

use super::applyhome::service_key;
use super::{RETRY, Retry, request_text};

const TRADE_URL: &str = "https://apis.data.go.kr/1613000/RTMSDataSvcAptTradeDev/getRTMSDataSvcAptTradeDev";
const REGION_URL: &str = "https://apis.data.go.kr/1741000/StanReginCd/getStanReginCdList";
const ROWS: usize = 1000;
/// District-months read per night, retries of a failed run included. One is
/// one API call, or two for the few with over 1,000 deals; the portal allows
/// 10,000 calls a day per API. About 6,500 are left for the backfill, so all
/// months since 2006 (some 63,000 district-months) take about nine nights.
const CALL_BUDGET: usize = 7500;
/// Months every page works from, the current one included.
pub const MONTHS: u32 = 24;
/// First month kept: 실거래가 신고 began, and the ministry publishes, with it.
pub const HISTORY_FROM: NaiveDate = NaiveDate::from_ymd_opt(2006, 1, 1).unwrap();
/// Months re-read on every run, the current one included.
const REFRESH_MONTHS: u32 = 3;
/// Older months re-read per run, longest unread first: about 5,300 of them
/// for the trades (four weeks for a round), 2,500 for the rents (two weeks).
pub(crate) const RECHECK: usize = 200;
/// Months before those, re-read per run once all are stored (seven to ten
/// months for a round: a deal that old hardly ever changes).
pub(crate) const RECHECK_HISTORY: usize = 200;
/// Pages read per district-month at most.
const MAX_PAGES: usize = 30;
/// Stop after this many failed calls in a row (key not approved, outage).
pub(crate) const MAX_FAILURES_IN_ROW: usize = 5;
/// Pause after every trade call. The portal answers HTTP 429 when calls
/// come back to back, so a run of 7,500 calls takes about 2 h 40 min.
pub(crate) const CALL_GAP: std::time::Duration = std::time::Duration::from_millis(1200);
/// A 429 needs a longer cool-down than the shared 2/4/8 s retry gives.
pub(crate) const TRADE_RETRY: Retry =
    Retry { attempts: 4, base: std::time::Duration::from_secs(15), max_wait: std::time::Duration::from_secs(60) };
/// How long after a failed run its fetched months are still good enough to
/// skip. Under a day, so the next day's run reads everything again.
const RESUME_HOURS: i32 = 12;
/// A stored month with at least this many rows is not emptied because of an
/// answer without rows: that is an API fault, not every deal disappearing.
const TRUST_EMPTY_BELOW: usize = 5;

/// One deal as stored.
#[derive(Debug, PartialEq, Eq, Hash, sqlx::FromRow)]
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

/// One page of an answer.
#[derive(Debug)]
pub struct Page<T> {
    pub rows: Vec<T>,
    /// `<item>` blocks, those left out of `rows` as unusable included.
    pub items: usize,
    /// Rows of the whole answer, as the API counts them.
    pub total: Option<usize>,
}

/// A page read with `parse`, or the API's error code.
pub(crate) fn parse_page_with<T>(xml: &str, source: &str, parse: fn(&str) -> Option<T>) -> Result<Page<T>, String> {
    let code = tag(xml, "resultCode").or_else(|| tag(xml, "returnReasonCode")).map(|c| c.into_owned()).unwrap_or_default();
    // NODATA_ERROR: the portal's other way to say that there are no rows.
    if matches!(code.as_str(), "03" | "003") {
        return Ok(Page { rows: Vec::new(), items: 0, total: Some(0) });
    }
    if !matches!(code.as_str(), "00" | "000") {
        let auth = tag(xml, "returnAuthMsg").map(|c| c.into_owned()).unwrap_or_default();
        let safe = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect::<String>();
        return Err(format!("{source} returned status {} {}", safe(&code), safe(&auth)).trim().to_string());
    }
    let items = items(xml);
    let total = tag(xml, "totalCount").and_then(|t| t.parse().ok());
    Ok(Page { items: items.len(), rows: items.into_iter().filter_map(parse).collect(), total })
}

pub fn parse_page(xml: &str) -> Result<Page<Trade>, String> {
    parse_page_with(xml, "실거래가 API", parse_trade)
}

/// The pages of one district-month put together.
pub struct Answer<T> {
    pub rows: Vec<T>,
    items: usize,
    total: Option<usize>,
    /// The count changed between two pages, so rows may have moved from one
    /// page to another.
    moved: bool,
}

impl<T> Default for Answer<T> {
    fn default() -> Self {
        Answer { rows: Vec::new(), items: 0, total: None, moved: false }
    }
}

impl<T> Answer<T> {
    /// Add the next page; true when there is nothing more to read.
    pub fn add(&mut self, page: Page<T>) -> bool {
        self.moved |= matches!((self.total, page.total), (Some(a), Some(b)) if a != b);
        self.total = page.total.or(self.total);
        self.items += page.items;
        self.rows.extend(page.rows);
        page.items == 0 || self.total.is_none_or(|t| self.items >= t)
    }

    /// Whether every row the API counted arrived. Saving less would delete
    /// the stored rows that are missing from the answer.
    pub fn is_complete(&self) -> bool {
        !self.moved && self.total.map_or(self.items == 0, |t| self.items >= t)
    }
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
    request_text(|| http.get(url).query(params), source, retry).await
}

/// Why a district-month could not be read.
pub(crate) enum FetchError {
    /// The API did not answer, or answered with an error.
    Api(String),
    /// It answered, twice, with fewer rows than it counted.
    Incomplete(String),
}

/// Every row of one district-month, page by page. An incomplete answer is
/// read once more, then refused.
pub(crate) async fn fetch_month<T>(
    http: &reqwest::Client,
    url: &str,
    source: &str,
    key: &str,
    (region, month): (&str, NaiveDate),
    parse: fn(&str) -> Result<Page<T>, String>,
) -> Result<Vec<T>, FetchError> {
    let mut problem = String::new();
    for _ in 0..2 {
        let mut answer = Answer::default();
        for page in 1..=MAX_PAGES {
            let params = [
                ("serviceKey", key.to_string()),
                ("LAWD_CD", region.to_string()),
                ("DEAL_YMD", month.format("%Y%m").to_string()),
                ("pageNo", page.to_string()),
                ("numOfRows", ROWS.to_string()),
            ];
            let xml = get_text(http, url, &params, source, TRADE_RETRY).await;
            tokio::time::sleep(CALL_GAP).await;
            if answer.add(xml.and_then(|xml| parse(&xml)).map_err(FetchError::Api)?) {
                break;
            }
        }
        if answer.is_complete() {
            return Ok(answer.rows);
        }
        let total = answer.total.map_or("unknown".to_string(), |t| t.to_string());
        problem = format!("{source} answered {} of {total} rows", answer.items);
    }
    Err(FetchError::Incomplete(problem))
}

/// What to change so that the `stored` rows (with their ids) become `fetched`:
/// ids to delete and rows to insert. Equal rows are matched one to one (two
/// identical deals are two rows).
pub(crate) fn diff<'a, T: Eq + Hash>(stored: Vec<(i64, T)>, fetched: &[&'a T]) -> (Vec<i64>, Vec<&'a T>) {
    let mut have: HashMap<T, Vec<i64>> = HashMap::with_capacity(stored.len());
    for (id, row) in stored {
        have.entry(row).or_default().push(id);
    }
    let added = fetched.iter().copied().filter(|row| have.get_mut(*row).and_then(Vec::pop).is_none()).collect();
    (have.into_values().flatten().collect(), added)
}

/// Whether an answer of `fetched` rows may replace `stored` ones.
pub(crate) fn plausible(stored: usize, fetched: usize) -> bool {
    fetched > 0 || stored < TRUST_EMPTY_BELOW
}

/// `first_seen` of every `new` row: that of the row in `gone` it replaces
/// when the same deal was cancelled or corrected, `today` for any other.
/// Old rows are matched one to one, closest corrections first.
fn first_seen(gone: &[(Trade, Option<NaiveDate>)], new: &[&Trade], today: Option<NaiveDate>) -> Vec<Option<NaiveDate>> {
    let same_flat = |a: &Trade, b: &Trade| (&a.dong, &a.jibun, a.area) == (&b.dong, &b.jibun, b.area);
    let passes: [&dyn Fn(&Trade, &Trade) -> bool; 4] = [
        // Cancelled, renamed, or 직거래 corrected.
        &|a, b| same_flat(a, b) && (a.deal_date, a.floor, a.price) == (b.deal_date, b.floor, b.price),
        &|a, b| same_flat(a, b) && (&a.apt_name, a.deal_date, a.floor) == (&b.apt_name, b.deal_date, b.floor),
        &|a, b| same_flat(a, b) && (&a.apt_name, a.deal_date, a.price) == (&b.apt_name, b.deal_date, b.price),
        &|a, b| same_flat(a, b) && (&a.apt_name, a.floor, a.price) == (&b.apt_name, b.floor, b.price),
    ];
    let mut left: Vec<&(Trade, Option<NaiveDate>)> = gone.iter().collect();
    let mut found: Vec<Option<Option<NaiveDate>>> = vec![None; new.len()];
    for same in passes {
        for (row, seen) in new.iter().zip(&mut found).filter(|(_, seen)| seen.is_none()) {
            if let Some(at) = left.iter().position(|(old, _)| same(old, row)) {
                *seen = Some(left.swap_remove(at).1);
            }
        }
    }
    found.into_iter().map(|seen| seen.unwrap_or(today)).collect()
}

/// Whether a deal that is not stored yet was reported since the last run:
/// the month was read before, or it has just begun and the month before it
/// was read. What a first read of any other month (the history, a new
/// 시군구) returns may have been public for years.
async fn is_followed(tx: &mut sqlx::PgConnection, region: &str, month: NaiveDate, today: NaiveDate) -> sqlx::Result<bool> {
    let known = if month == month_start(today, 0) { month_start(month, 1) } else { month };
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM projects_apttrade_month WHERE region_code = $1 AND deal_month IN ($2, $3))")
        .bind(region)
        .bind(month)
        .bind(known)
        .fetch_one(tx)
        .await
}

/// Bring one district-month in line with what the API returned `today`, the
/// day new deals are marked with ([`first_seen`]). Returns the rows written
/// or deleted, or None when the answer was not believed.
pub async fn save_month(db: &PgPool, region: &str, month: NaiveDate, trades: &[Trade], today: NaiveDate) -> anyhow::Result<Option<usize>> {
    let next = month_start(month + Duration::days(40), 0);
    let trades: Vec<&Trade> = trades.iter().filter(|t| t.deal_date >= month && t.deal_date < next).collect();
    let mut tx = db.begin().await?;
    let stored = sqlx::query(
        "SELECT id, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct, first_seen
         FROM projects_apttrade WHERE region_code = $1 AND deal_date >= $2 AND deal_date < $3",
    )
    .bind(region)
    .bind(month)
    .bind(next)
    .fetch_all(&mut *tx)
    .await?;
    if !plausible(stored.len(), trades.len()) {
        return Ok(None);
    }
    let rows = stored.iter().map(|r| Ok((r.try_get("id")?, Trade::from_row(r)?))).collect::<sqlx::Result<Vec<_>>>()?;
    let (gone, new) = diff(rows, &trades);
    if !gone.is_empty() {
        sqlx::query("DELETE FROM projects_apttrade WHERE id = ANY($1)").bind(&gone).execute(&mut *tx).await?;
    }
    if !new.is_empty() {
        let ids: HashSet<i64> = gone.iter().copied().collect();
        let mut replaced = Vec::with_capacity(gone.len());
        for row in &stored {
            if ids.contains(&row.try_get("id")?) {
                replaced.push((Trade::from_row(row)?, row.try_get("first_seen")?));
            }
        }
        let today = is_followed(&mut tx, region, month, today).await?.then_some(today);
        sqlx::query(
            "INSERT INTO projects_apttrade (region_code, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct, first_seen)
             SELECT $1, d, n, g, j, a, f, p, y, c, r, s
             FROM UNNEST($2::date[], $3::text[], $4::text[], $5::text[], $6::numeric[], $7::int2[], $8::int4[], $9::int2[], $10::bool[], $11::bool[], $12::date[])
               AS t(d, n, g, j, a, f, p, y, c, r, s)",
        )
        .bind(region)
        .bind(new.iter().map(|t| t.deal_date).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.apt_name.as_str()).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.dong.as_str()).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.jibun.as_str()).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.area).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.floor).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.price).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.build_year).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.cancelled).collect::<Vec<_>>())
        .bind(new.iter().map(|t| t.direct).collect::<Vec<_>>())
        .bind(first_seen(&replaced, &new, today))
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
    Ok(Some(gone.len() + new.len()))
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

/// District-months.
pub(crate) type Months = HashSet<(String, NaiveDate)>;

/// Months the last run fetched before it failed or was cut off: fetched
/// after the job's last success (a success is recorded after its last
/// month, so nothing is skipped then).
pub async fn resume(db: &PgPool, job: &str, fetched_at: &[(String, NaiveDate, DateTime<Utc>)]) -> sqlx::Result<Months> {
    let (since,): (DateTime<Utc>,) = sqlx::query_as(
        "SELECT greatest((SELECT last_success_at FROM scheduler_job_status WHERE job = $1), now() - make_interval(hours => $2))",
    )
    .bind(job)
    .bind(RESUME_HOURS)
    .fetch_one(db)
    .await?;
    let done: Months = fetched_at.iter().filter(|(_, _, at)| *at > since).map(|(r, m, _)| (r.clone(), *m)).collect();
    if !done.is_empty() {
        println!("{job}: skipping {} district-month(s) the unfinished run already read.", done.len());
    }
    Ok(done)
}

/// What to fetch: the last `refresh` months everywhere, whatever the budget;
/// then, up to the budget, older months (up to `keep`) that were never
/// fetched, newest first; the `recheck` of those that were read longest ago;
/// and the same two steps for the months from `keep` up to `history`. Months
/// already `done` by an unfinished run are left out. They count towards the
/// budget, and so does everything else read today (the portal counts calls by
/// the day), so neither retries nor a second run use up the daily quota.
pub struct Plan<'a> {
    pub regions: &'a [String],
    pub fetched_at: &'a [(String, NaiveDate, DateTime<Utc>)],
    pub done: &'a Months,
    pub today: NaiveDate,
    pub budget: usize,
    pub refresh: u32,
    pub keep: u32,
    pub recheck: usize,
    /// Same as `keep` when there is no history to collect.
    pub history: u32,
    pub recheck_history: usize,
}

impl Plan<'_> {
    pub fn months(&self) -> Vec<(String, NaiveDate)> {
        let fetched: Months = self.fetched_at.iter().map(|(r, m, _)| (r.clone(), *m)).collect();
        let mut months = self.missing(0..self.refresh, self.done);
        let mut rest = self.missing(self.refresh..self.keep, &fetched);
        rest.extend(self.longest_unread(self.refresh..self.keep, self.recheck));
        rest.extend(self.missing(self.keep..self.history, &fetched));
        rest.extend(self.longest_unread(self.keep..self.history, self.recheck_history));
        let midnight = self.today.and_time(NaiveTime::MIN).and_utc() - Duration::hours(9);
        let spent = self.fetched_at.iter().filter(|(_, _, at)| *at >= midnight).count().max(self.done.len());
        rest.truncate(self.budget.saturating_sub(months.len() + spent));
        months.extend(rest);
        months
    }

    /// The months `back` months ago, newest first, that are not in `have`.
    fn missing(&self, back: std::ops::Range<u32>, have: &Months) -> Vec<(String, NaiveDate)> {
        back.map(|b| month_start(self.today, b))
            .flat_map(|month| self.regions.iter().map(move |r| (r.clone(), month)))
            .filter(|key| !have.contains(key))
            .collect()
    }

    /// The `limit` stored months in `back` that were read longest ago. Those
    /// the unfinished run read count towards the limit.
    fn longest_unread(&self, back: std::ops::Range<u32>, limit: usize) -> Vec<(String, NaiveDate)> {
        if back.is_empty() {
            return Vec::new();
        }
        let (newest, oldest) = (month_start(self.today, back.start), month_start(self.today, back.end - 1));
        let active: HashSet<&String> = self.regions.iter().collect();
        let mut old: Vec<_> = self.fetched_at.iter().filter(|(r, m, _)| (oldest..=newest).contains(m) && active.contains(r)).collect();
        old.sort_by_key(|(r, m, at)| (*at, *m, r));
        let (read, unread): (Vec<_>, Vec<_>) = old.into_iter().map(|(r, m, _)| (r.clone(), *m)).partition(|key| self.done.contains(key));
        unread.into_iter().take(limit.saturating_sub(read.len())).collect()
    }
}

/// Months from `first` up to `today`, both included.
pub(crate) fn months_since(first: NaiveDate, today: NaiveDate) -> u32 {
    ((today.year() - first.year()) * 12 + today.month() as i32 - first.month() as i32 + 1).max(0) as u32
}

/// Delete the deals (and month rows, in `{table}_month`) that are no longer
/// kept: everything before `first`, and what is older than `recent` of retired
/// 시군구 codes (it is collected again under the new ones).
pub(crate) async fn prune_table(db: &PgPool, table: &'static str, first: NaiveDate, recent: NaiveDate) -> sqlx::Result<()> {
    let retired: Vec<(String,)> = sqlx::query_as("SELECT code FROM projects_region WHERE NOT active").fetch_all(db).await?;
    let retired: Vec<String> = retired.into_iter().map(|r| r.0).collect();
    for (table, column) in [(table.to_string(), "deal_date"), (format!("{table}_month"), "deal_month")] {
        let old = format!("DELETE FROM {table} WHERE {column} < $1");
        sqlx::query(sqlx::AssertSqlSafe(old)).bind(first).execute(db).await?;
        let moved = format!("DELETE FROM {table} WHERE region_code = ANY($1) AND {column} < $2");
        sqlx::query(sqlx::AssertSqlSafe(moved)).bind(&retired).bind(recent).execute(db).await?;
    }
    Ok(())
}

pub async fn prune(db: &PgPool, today: NaiveDate) -> sqlx::Result<()> {
    prune_table(db, "projects_apttrade", HISTORY_FROM, month_start(today, MONTHS - 1)).await
}

/// sync_apt_trades.
pub async fn sync(db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    if api_key.is_empty() {
        anyhow::bail!("Missing required environment variable: DATA_GO_KR_API_KEY");
    }
    let key = service_key(api_key);
    refresh_regions(db, http, &key).await?;
    let today = crate::util::today_kst();
    let recent = month_start(today, MONTHS - 1);
    let regions: Vec<(String,)> = sqlx::query_as("SELECT code FROM projects_region WHERE active ORDER BY code").fetch_all(db).await?;
    let regions: Vec<String> = regions.into_iter().map(|r| r.0).collect();
    let fetched_at: Vec<(String, NaiveDate, DateTime<Utc>)> =
        sqlx::query_as("SELECT region_code, deal_month, fetched_at FROM projects_apttrade_month WHERE deal_month >= $1")
            .bind(HISTORY_FROM)
            .fetch_all(db)
            .await?;
    let done = resume(db, "sync_apt_trades", &fetched_at).await?;
    let plan = Plan {
        regions: &regions,
        fetched_at: &fetched_at,
        done: &done,
        today,
        budget: CALL_BUDGET,
        refresh: REFRESH_MONTHS,
        keep: MONTHS,
        recheck: RECHECK,
        history: months_since(HISTORY_FROM, today),
        recheck_history: RECHECK_HISTORY,
    };
    let (mut saved_months, mut read, mut written) = (0, 0, 0);
    let (mut history_months, mut history_rows) = (0, 0);
    let mut failures_in_row = 0;
    let mut failures = Vec::new();
    for (region, month) in plan.months() {
        match fetch_month(http, TRADE_URL, "실거래가 API", &key, (&region, month), parse_page).await {
            Ok(trades) => {
                failures_in_row = 0;
                match save_month(db, &region, month, &trades, today).await? {
                    Some(rows) => written += rows,
                    None => failures.push(format!("{region} {}: empty answer for a month with trades; kept them", month.format("%Y-%m"))),
                }
                saved_months += 1;
                read += trades.len();
                if month < recent {
                    history_months += 1;
                    history_rows += trades.len();
                }
            }
            // An old month that is not stored yet is simply asked for again
            // tomorrow; it is no reason to retry the whole run or to alert.
            Err(FetchError::Incomplete(e)) if month < recent => {
                failures_in_row = 0;
                println!("{region} {}: {e}; asking again on the next run", month.format("%Y-%m"));
            }
            // The API works, so the other months are still worth reading.
            Err(FetchError::Incomplete(e)) => {
                failures_in_row = 0;
                failures.push(format!("{region} {}: {e}; kept the stored rows", month.format("%Y-%m")));
            }
            Err(FetchError::Api(e)) => {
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
    prune(db, today).await?;
    println!(
        "Read {read} apartment trade(s) in {saved_months} district-month(s); {written} row(s) changed. \
         Older than two years: {history_rows} trade(s) in {history_months} of those district-month(s)."
    );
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
        let Page { rows: trades, items, total } = parse_page(SAMPLE).unwrap();
        assert_eq!((items, total), (3, Some(2)));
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
        let trades = parse_page(SAMPLE).unwrap().rows;
        // The cancelled deal is left out.
        let refs: Vec<&Trade> = trades.iter().collect();
        assert_eq!(month_stats(&refs), (1, Some(425000), Some(16543)));
    }

    #[test]
    fn plans_refresh_then_backfill_then_recheck() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let regions = vec!["11110".to_string(), "11140".to_string()];
        let at = |hour: i64| DateTime::<Utc>::UNIX_EPOCH + Duration::hours(hour);
        let key = |r: &str, back| (r.to_string(), month_start(today, back));
        let fetched_at = vec![("11110".to_string(), month_start(today, 3), at(0))];
        let none = Months::new();
        let plan = Plan {
            regions: &regions,
            fetched_at: &fetched_at,
            done: &none,
            today,
            budget: 8,
            refresh: REFRESH_MONTHS,
            keep: MONTHS,
            recheck: 2,
            history: MONTHS,
            recheck_history: 0,
        };
        let p = plan.months();
        assert_eq!(p.len(), 8);
        assert_eq!((&p[0], &p[6], &p[7]), (&key("11110", 0), &key("11140", 3), &key("11110", 4)));
        // After a cut-off run, what it read is left out, counts towards the
        // budget, and the rest keeps its order.
        let done = Months::from([key("11110", 0), key("11140", 0)]);
        let p = Plan { done: &done, ..plan }.months();
        assert_eq!(p[0], key("11110", 1));
        assert_eq!((p.len(), p.last()), (6, Some(&key("11110", 4))));
        // The last three months are read even when the budget is used up.
        assert_eq!(Plan { budget: 0, ..plan }.months().len(), 6);

        // Everything stored: the months read longest ago are re-read, but
        // not those of a retired district or beyond the months kept.
        let mut fetched_at: Vec<_> =
            (0..5).flat_map(|back| ["11110", "11140"].map(|r| (r.to_string(), month_start(today, back), at(100 - back as i64)))).collect();
        fetched_at.push(("46150".to_string(), month_start(today, 4), at(0)));
        fetched_at.push(("11110".to_string(), month_start(today, 5), at(0)));
        let plan = Plan { fetched_at: &fetched_at, budget: 100, keep: 5, history: 5, ..plan };
        let p = plan.months();
        assert_eq!(p.len(), 6 + 2);
        assert_eq!(p[6..], [key("11110", 4), key("11140", 4)]);
        // A retry does not start another round.
        let done = Months::from([key("11110", 4)]);
        let p = Plan { done: &done, ..plan }.months();
        assert_eq!(p[6..], [key("11140", 4)]);

        // The history: the missing months come after the recent re-reads, and
        // stored ones are re-read once nothing is missing.
        let plan = Plan { history: 7, recheck_history: 1, ..plan };
        let p = plan.months();
        assert_eq!(p[6..], [key("11110", 4), key("11140", 4), key("11140", 5), key("11110", 6), key("11140", 6), key("11110", 5)]);
        assert_eq!(Plan { budget: 9, ..plan }.months().last(), Some(&key("11140", 5)));
    }

    /// A second run on the same day must not spend the daily quota again.
    #[test]
    fn budget_counts_what_was_read_today() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let regions = vec!["11110".to_string()];
        let none = Months::new();
        // Midnight in Korea is 15:00 UTC of the day before.
        let read_at = |minute| NaiveDate::from_ymd_opt(2026, 12, 23).unwrap().and_hms_opt(14, minute, 0).unwrap().and_utc();
        let months = |minutes: i64| -> usize {
            let fetched_at: Vec<_> =
                (0..10).map(|back| ("11110".to_string(), month_start(today, back), read_at(0) + Duration::minutes(minutes))).collect();
            let (regions, fetched_at) = (&regions[..], &fetched_at[..]);
            Plan { regions, fetched_at, done: &none, today, budget: 20, refresh: 3, keep: 24, recheck: 0, history: 240, recheck_history: 0 }
                .months()
                .len()
        };
        assert_eq!(months(59), 20, "read yesterday");
        assert_eq!(months(60), 10, "read today");
    }

    /// The API's own code for "no rows" is an answer, not a failure.
    #[test]
    fn reads_no_data_as_an_empty_page() {
        let page = |code: &str| parse_page(&format!("<response><header><resultCode>{code}</resultCode></header></response>"));
        let empty = page("03").unwrap();
        assert_eq!((empty.rows.len(), empty.items, empty.total), (0, 0, Some(0)));
        assert!(page("22").is_err());
    }

    #[test]
    fn history_starts_with_the_first_published_month() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        for today in [d(2026, 12, 24), d(2027, 1, 1)] {
            assert_eq!(month_start(today, months_since(HISTORY_FROM, today) - 1), d(2006, 1, 1));
        }
    }

    fn page(items: usize, total: Option<usize>) -> Page<usize> {
        Page { rows: (0..items).collect(), items, total }
    }

    #[test]
    fn refuses_incomplete_answers() {
        let read = |pages: Vec<Page<usize>>| {
            let mut answer = Answer::default();
            let more = pages.into_iter().map(|p| !answer.add(p)).collect::<Vec<_>>();
            (more, answer.is_complete())
        };
        assert_eq!(read(vec![page(1000, Some(1300)), page(300, Some(1300))]), (vec![true, false], true));
        assert_eq!(read(vec![page(0, Some(0))]), (vec![false], true));
        assert_eq!(read(vec![page(0, None)]), (vec![false], true));
        // The second page came back empty, short of rows, or without a count.
        assert_eq!(read(vec![page(1000, Some(2300)), page(0, Some(2300))]), (vec![true, false], false));
        assert_eq!(read(vec![page(1000, Some(2300)), page(0, None)]), (vec![true, false], false));
        assert!(!read(vec![page(700, Some(2300))]).1);
        assert!(!read(vec![page(700, None)]).1);
        // A deal published between two pages moves rows from page to page.
        assert!(!read(vec![page(1000, Some(1300)), page(301, Some(1301))]).1);
    }

    /// Serves `pages` for pageNo 1, 2, … and counts the calls.
    async fn fake_api(pages: Vec<String>) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = calls.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap();
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let number = request.split("pageNo=").nth(1).unwrap().split('&').next().unwrap().parse::<usize>().unwrap();
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let body = &pages[number - 1];
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                socket.write_all(head.as_bytes()).await.unwrap();
                socket.write_all(body.as_bytes()).await.unwrap();
            }
        });
        (url, calls)
    }

    #[tokio::test]
    async fn reads_every_page_or_nothing() {
        let item = "<item><aptNm>은마</aptNm><dealAmount>250,000</dealAmount><dealDay>3</dealDay><dealMonth>11</dealMonth><dealYear>2026</dealYear><excluUseAr>84.43</excluUseAr></item>";
        let answer = |n: usize, total: usize| {
            format!(
                "<response><header><resultCode>000</resultCode></header><body><items>{}</items><totalCount>{total}</totalCount></body></response>",
                item.repeat(n)
            )
        };
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let read = async |pages: Vec<String>| {
            let (url, calls) = fake_api(pages).await;
            let got = fetch_month(&http, &url, "실거래가 API", "key", ("11680", month), parse_page).await;
            (got, calls.load(std::sync::atomic::Ordering::SeqCst))
        };
        let (whole, cut) = tokio::join!(read(vec![answer(1000, 1300), answer(300, 1300)]), read(vec![answer(1000, 2300), answer(0, 2300)]));
        assert!(matches!(whole, (Ok(rows), 2) if rows.len() == 1300));
        assert!(matches!(cut, (Err(FetchError::Incomplete(e)), 4) if e == "실거래가 API answered 1000 of 2300 rows"));
    }

    #[test]
    fn writes_only_the_difference() {
        let trades = parse_page(SAMPLE).unwrap().rows;
        let (a, b) = (&trades[0], &trades[1]);
        let copy = || parse_page(SAMPLE).unwrap().rows.into_iter();
        let stored = |ids: [i64; 2]| ids.into_iter().zip(copy()).collect::<Vec<_>>();
        assert_eq!(diff(stored([1, 2]), &[b, a]), (vec![], vec![]));
        assert_eq!(diff(stored([1, 2]), &[a]), (vec![2], vec![]));
        // Two identical deals are two rows.
        assert_eq!(diff(stored([1, 2]), &[a, a, b]), (vec![], vec![a]));
        assert_eq!(diff(vec![], &[a]), (vec![], vec![a]));
        assert!(plausible(300, 1) && plausible(4, 0) && !plausible(300, 0));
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
