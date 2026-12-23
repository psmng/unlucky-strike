//! 아파트 단지 pages job: no API calls. Reads the 매매 (`projects_apttrade`)
//! and 전월세 (`projects_aptrent`) rows the trade and rent jobs collected,
//! one 시군구 at a time, and keeps one row per complex in
//! `projects_aptcomplex` with everything its page shows (per-area prices,
//! monthly medians, 전세가율, recent deals, rank in the district), so a
//! complex page reads a single row.
//!
//! A complex is (시군구, 법정동, 지번, 단지명) as the 국토교통부 data writes
//! it. Rows are never deleted, so ids (and URLs) stay the same; a complex
//! whose deals all aged out keeps its row with `summary` NULL.
//!
//! Only the busiest complexes are indexable (sitemap, no noindex): the top
//! [`INDEX_LIMIT`] by 12-month trades with at least [`INDEX_MIN_TRADES`],
//! and a complex once indexed stays so while it has [`KEEP_MIN_TRADES`], so
//! pages near the cut do not flip between index and noindex.
//!
//! Bulk deals are left out of counts, medians, charts and ranks (listed,
//! marked 일괄): a developer selling unsold units, a public body buying
//! rental stock or a 정비사업 buy-out files dozens of deals on one day, which
//! would otherwise rank a complex nobody searches for above busy ones and
//! drag its medians. See [`bulk_dates`].
//!
//! The years before the last [`SALE_MONTHS`] only add the long-term prices
//! ([`add_history`]): yearly and quarterly medians, of 전세 too, and the
//! highest deal. They
//! do not make a complex: one whose deals are all older has no page.
//!
//! The run also refills `projects_aptnews`, the deals first seen in the last
//! week ([`super::apt_news`]).
//!
//! Windows are whole months (this month included), so a summary changes
//! only when deals change or a month turns, and unchanged rows are not
//! rewritten.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use super::apt_trade::{median, month_start};
use super::{apt_news, apt_rent, apt_trade};

/// Complexes indexed by trade count (the first batch; raise to widen).
pub const INDEX_LIMIT: i64 = 500;
/// 12-month trades a complex needs to enter the index.
pub const INDEX_MIN_TRADES: i32 = 12;
/// Months (of the last 12) with a trade a complex needs to enter the index,
/// so steady demand beats one busy month.
pub const INDEX_MIN_MONTHS: i16 = 6;
/// 12-month trades and active months an indexed complex needs to stay.
pub const KEEP_MIN_TRADES: i32 = 6;
pub const KEEP_MIN_MONTHS: i16 = 3;
/// Deals of one complex on one day that make a bulk day, when most are
/// 직거래 or share a price; any day with [`BULK_ALWAYS`] deals is bulk.
pub const BULK_MIN: usize = 5;
pub const BULK_ALWAYS: usize = 10;
/// Months of 매매 listed and compared; older ones feed [`add_history`].
pub const SALE_MONTHS: u32 = 24;
/// Months of 전월세 shown ; older 전세 contracts feed [`add_history`].
pub const RENT_MONTHS: u32 = 13;
/// Recent 전월세 contracts kept per complex.
const RECENT_RENTS: usize = 40;
/// 12-month trades a complex needs to be ranked by price in its district.
const RANK_MIN_TRADES: u32 = 3;
const SUMMARY_VERSION: u8 = 3;

/// One deal of a summary: date, price or 보증금 (만원), floor.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Deal {
    pub d: NaiveDate,
    pub p: i32,
    pub f: Option<i16>,
}

/// The highest 매매 of an area.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TopDeal {
    pub d: NaiveDate,
    pub p: i32,
    pub f: Option<i16>,
    /// 직거래
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub x: bool,
}

/// One year of 매매 of an area: count, median, highest and lowest price
/// (those two without 직거래 when there are brokered deals).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct YearPt {
    pub y: i32,
    pub n: u32,
    pub p: i32,
    pub h: i32,
    pub l: i32,
    /// 전세 median, when the whole year is stored (this year: so far).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub j: Option<i32>,
}

/// One 매매 (short keys: a busy complex has hundreds).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TradePt {
    pub d: NaiveDate,
    /// 전용면적 ㎡
    pub a: f64,
    pub f: Option<i16>,
    /// 만원
    pub p: i32,
    /// 해제
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub c: bool,
    /// 직거래
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub x: bool,
    /// 일괄 거래 (see [`bulk_dates`])
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub b: bool,
    /// Day it was first seen (see [`apt_news::posted`]); None for deals
    /// collected before that was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<NaiveDate>,
}

/// One 전월세 contract.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct RentPt {
    pub d: NaiveDate,
    pub a: f64,
    pub f: Option<i16>,
    /// 보증금 만원
    pub dep: i32,
    /// 월세 만원 (0 = 전세)
    pub m: i32,
    /// 갱신 계약
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rn: bool,
    /// 계약갱신요구권 사용
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rr: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pd: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pm: Option<i32>,
}

/// One month of one area: 매매 count and median, 전세 count and median.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MonthPt {
    pub m: NaiveDate,
    pub sn: u32,
    pub sp: Option<i32>,
    pub jn: u32,
    pub jp: Option<i32>,
}

/// Prices of one 전용면적 group (whole ㎡, e.g. 84.93 and 84.97 -> 84).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct AreaStat {
    pub key: i32,
    pub lo: f64,
    pub hi: f64,
    /// 매매 in the last 12 months and the 12 before (해제 excluded).
    pub n12: u32,
    pub n_prev: u32,
    pub last: Option<Deal>,
    pub med12: Option<i32>,
    pub med_prev: Option<i32>,
    pub med3: Option<i32>,
    pub high: Option<Deal>,
    pub low: Option<Deal>,
    /// 매매 median of the last 6 months (the 전세가율 base).
    pub sale6: Option<i32>,
    /// 전세 / 월세 of the last 6 months.
    pub jn6: u32,
    pub jmed6: Option<i32>,
    pub jlast: Option<Deal>,
    pub wn6: u32,
    pub wdep6: Option<i32>,
    pub wrent6: Option<i32>,
    /// 전세 median over 매매 median (6 months, else 매매 over 12 months), %.
    pub ratio: Option<f64>,
    /// True when the ratio used the 12-month 매매 median.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ratio_12m: bool,
    /// The 전세가율 as it was six months ago: both medians over the six
    /// months before the last six.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_prev: Option<f64>,
    pub months: Vec<MonthPt>,
    /// Highest 매매 since [`Summary::from`]; a 직거래 only when the area has
    /// no brokered deal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<TopDeal>,
    /// Latest brokered 매매 of the last 24 months, to compare with `top`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brokered: Option<Deal>,
    /// Years since then with a 매매, oldest first; empty when every deal is
    /// within the last 24 months (`months` shows those).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub years: Vec<YearPt>,
    /// Quarter (year * 4 + 0..=3) and median 매매 price, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quarters: Vec<(i32, i32)>,
    /// The same of 전세 since [`Summary::jeonse_from`], for areas with `years`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jeonse_quarters: Vec<(i32, i32)>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Summary {
    pub v: u8,
    pub build_year: Option<i16>,
    /// 매매 (해제 excluded) in the last 12 / 3 months and the 12 before.
    pub n12: u32,
    pub n3: u32,
    pub n_prev: u32,
    /// Months of the last 12 with a 매매.
    #[serde(default)]
    pub months12: u32,
    /// Bulk deals of the last 24 months (not in the counts above).
    #[serde(default)]
    pub bulk: u32,
    /// 전월세 in the last 12 months: all, 전세, 월세.
    pub r12: u32,
    pub j12: u32,
    pub w12: u32,
    /// Median 매매 price per 3.3㎡ (전용), last 12 months, 만원.
    pub per_pyeong: Option<i32>,
    pub last_trade: Option<NaiveDate>,
    pub last_rent: Option<NaiveDate>,
    pub areas: Vec<AreaStat>,
    /// Key of the area with the most deals.
    pub main: Option<i32>,
    /// 매매 of the last 24 months, newest first, 해제 included.
    pub trades: Vec<TradePt>,
    /// Newest 전월세 contracts.
    pub rents: Vec<RentPt>,
    /// 갱신 contracts in the last 12 months, those using the 갱신요구권, and
    /// the median 보증금 raise of 전세 renewals (%).
    pub renewals: u32,
    pub rr_used: u32,
    pub raise_n: u32,
    pub raise_pct: Option<f64>,
    /// Place by `per_pyeong` among the district's complexes with enough trades.
    pub rank: Option<(u32, u32)>,
    pub region_per_pyeong: Option<i32>,
    /// First month of the long-term prices: every month of the district from
    /// here on is stored. None while only the last 24 months are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<NaiveDate>,
    /// The same for 전세. None while only the last 13 months are stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jeonse_from: Option<NaiveDate>,
}

/// A 전세 contract of the years before [`RENT_MONTHS`].
#[derive(Debug, Clone)]
pub struct JeonseRow {
    pub deal_date: NaiveDate,
    pub apt_name: String,
    pub dong: String,
    pub jibun: String,
    pub area: f64,
    pub deposit: i32,
}

/// A 매매 row as read from the trade table.
#[derive(Debug, Clone)]
pub struct TradeRow {
    pub deal_date: NaiveDate,
    pub apt_name: String,
    pub dong: String,
    pub jibun: String,
    pub area: f64,
    pub floor: Option<i16>,
    pub price: i32,
    pub build_year: Option<i16>,
    pub cancelled: bool,
    pub direct: bool,
    /// Day the trade job first saw it, None before that was recorded.
    pub first_seen: Option<NaiveDate>,
}

/// A 전월세 row as read from the rent table.
#[derive(Debug, Clone)]
pub struct RentRow {
    pub deal_date: NaiveDate,
    pub apt_name: String,
    pub dong: String,
    pub jibun: String,
    pub area: f64,
    pub floor: Option<i16>,
    pub deposit: i32,
    pub monthly_rent: i32,
    pub build_year: Option<i16>,
    pub renewal: bool,
    pub rr_used: bool,
    pub pre_deposit: Option<i32>,
    pub pre_monthly_rent: Option<i32>,
}

/// (법정동, 지번, 단지명)
pub type Key = (String, String, String);

/// The rows of one complex.
#[derive(Debug, Default)]
pub struct Deals {
    pub trades: Vec<TradeRow>,
    pub rents: Vec<RentRow>,
    /// 매매 before the last [`SALE_MONTHS`].
    pub old: Vec<TradeRow>,
    /// 전세 before the last [`RENT_MONTHS`].
    pub old_jeonse: Vec<JeonseRow>,
}

fn med(values: &mut [f64]) -> Option<i32> {
    values.sort_by(f64::total_cmp);
    median(values).map(|v| v.round() as i32)
}

fn med_f(values: &mut [f64]) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    median(values)
}

pub fn area_key(area: f64) -> i32 {
    area.floor() as i32
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// 전세 over 매매 price in %, left out when it cannot be right.
fn jeonse_ratio(jeonse: Option<i32>, sale: Option<i32>) -> Option<f64> {
    let (jeonse, sale) = (jeonse?, sale.filter(|s| *s > 0)?);
    Some(round1(jeonse as f64 / sale as f64 * 100.0)).filter(|r| (10.0..=150.0).contains(r))
}

/// Group a district's rows by complex. A row without a 지번 joins the only
/// complex of that name in its 법정동 that has one (both APIs leave the
/// 지번 out now and then). The old rows join the complexes the others make and
/// are dropped when there is none (demolished, or renamed since).
pub fn group(trades: Vec<TradeRow>, rents: Vec<RentRow>, old: Vec<TradeRow>, old_jeonse: Vec<JeonseRow>) -> BTreeMap<Key, Deals> {
    let mut jibuns: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for (dong, name, jibun) in
        trades.iter().map(|t| (&t.dong, &t.apt_name, &t.jibun)).chain(rents.iter().map(|r| (&r.dong, &r.apt_name, &r.jibun)))
    {
        if !jibun.is_empty() {
            jibuns.entry((dong.clone(), name.clone())).or_default().insert(jibun.clone());
        }
    }
    let key = |dong: &str, name: &str, jibun: &str| -> Key {
        let jibun = if jibun.is_empty() {
            match jibuns.get(&(dong.to_string(), name.to_string())) {
                Some(set) if set.len() == 1 => set.iter().next().unwrap().clone(),
                _ => String::new(),
            }
        } else {
            jibun.to_string()
        };
        (dong.to_string(), jibun, name.to_string())
    };
    let mut out: BTreeMap<Key, Deals> = BTreeMap::new();
    for t in trades {
        out.entry(key(&t.dong, &t.apt_name, &t.jibun)).or_default().trades.push(t);
    }
    for r in rents {
        out.entry(key(&r.dong, &r.apt_name, &r.jibun)).or_default().rents.push(r);
    }
    for t in old {
        if let Some(deals) = out.get_mut(&key(&t.dong, &t.apt_name, &t.jibun)) {
            deals.old.push(t);
        }
    }
    for j in old_jeonse {
        if let Some(deals) = out.get_mut(&key(&j.dong, &j.apt_name, &j.jibun)) {
            deals.old_jeonse.push(j);
        }
    }
    out
}

/// Days on which a complex filed bulk deals: at least [`BULK_MIN`]
/// uncancelled 매매 with most of them 직거래 or three at one price, or at
/// least [`BULK_ALWAYS`]. A busy complex on a good day has a handful of
/// brokered deals at different prices; a developer, a public buyer or a
/// 정비사업 buy-out files dozens at once.
pub fn bulk_dates(trades: &[TradeRow]) -> HashSet<NaiveDate> {
    let mut by_day: HashMap<NaiveDate, Vec<&TradeRow>> = HashMap::new();
    for t in trades.iter().filter(|t| !t.cancelled) {
        by_day.entry(t.deal_date).or_default().push(t);
    }
    by_day
        .into_iter()
        .filter(|(_, day)| {
            let n = day.len();
            if n >= BULK_ALWAYS {
                return true;
            }
            if n < BULK_MIN {
                return false;
            }
            let direct = day.iter().filter(|t| t.direct).count();
            let mut prices: HashMap<i32, usize> = HashMap::new();
            for t in day {
                *prices.entry(t.price).or_default() += 1;
            }
            direct * 2 > n || prices.values().any(|c| *c >= 3)
        })
        .map(|(d, _)| d)
        .collect()
}

fn per_pyeong(price: i32, area: f64) -> Option<f64> {
    (area > 0.0).then(|| price as f64 / (area / 3.3058))
}

/// The page data of one complex. Rank and district median are filled by
/// [`rank`] once the whole district is summarized.
pub fn summarize(trades: &[TradeRow], rents: &[RentRow], today: NaiveDate) -> Summary {
    let m12 = month_start(today, 11);
    let m24 = month_start(today, 23);
    let m6 = month_start(today, 5);
    let m3 = month_start(today, 2);
    let bulk = bulk_dates(trades);
    let live: Vec<&TradeRow> = trades.iter().filter(|t| !t.cancelled && t.deal_date >= m24 && !bulk.contains(&t.deal_date)).collect();
    let rents: Vec<&RentRow> = rents.iter().filter(|r| r.deal_date >= month_start(today, RENT_MONTHS - 1)).collect();

    let mut keys: Vec<i32> = live.iter().map(|t| area_key(t.area)).chain(rents.iter().map(|r| area_key(r.area))).collect();
    keys.sort_unstable();
    keys.dedup();
    let mut areas = Vec::new();
    for key in keys {
        let sales: Vec<&&TradeRow> = live.iter().filter(|t| area_key(t.area) == key).collect();
        let leases: Vec<&&RentRow> = rents.iter().filter(|r| area_key(r.area) == key).collect();
        let all_areas: Vec<f64> = sales.iter().map(|t| t.area).chain(leases.iter().map(|r| r.area)).collect();
        let lo = all_areas.iter().copied().fold(f64::MAX, f64::min);
        let hi = all_areas.iter().copied().fold(f64::MIN, f64::max);
        let s12: Vec<&&&TradeRow> = sales.iter().filter(|t| t.deal_date >= m12).collect();
        let sprev: Vec<&&&TradeRow> = sales.iter().filter(|t| t.deal_date < m12).collect();
        let deal = |t: &TradeRow| Deal { d: t.deal_date, p: t.price, f: t.floor };
        let last = sales.iter().max_by_key(|t| t.deal_date).map(|t| deal(t));
        let high = s12.iter().max_by_key(|t| (t.price, t.deal_date)).map(|t| deal(t));
        let low = s12.iter().min_by_key(|t| (t.price, std::cmp::Reverse(t.deal_date))).map(|t| deal(t));
        let prices = |rows: &[&&&TradeRow]| -> Option<i32> { med(&mut rows.iter().map(|t| t.price as f64).collect::<Vec<_>>()) };
        let s6: Vec<&&&TradeRow> = s12.iter().copied().filter(|t| t.deal_date >= m6).collect();
        let s3: Vec<&&&TradeRow> = s12.iter().copied().filter(|t| t.deal_date >= m3).collect();
        let j6: Vec<&&&RentRow> = leases.iter().filter(|r| r.deal_date >= m6 && r.monthly_rent == 0).collect();
        let w6: Vec<&&&RentRow> = leases.iter().filter(|r| r.deal_date >= m6 && r.monthly_rent > 0).collect();
        let jmed6 = med(&mut j6.iter().map(|r| r.deposit as f64).collect::<Vec<_>>());
        let (med12, sale6) = (prices(&s12), prices(&s6));
        let (base, ratio_12m) = match (sale6, med12) {
            (Some(s), _) => (Some(s), false),
            (None, Some(s)) => (Some(s), true),
            _ => (None, false),
        };
        let ratio = jeonse_ratio(jmed6, base);
        let ratio_prev = jeonse_ratio(
            med(&mut leases
                .iter()
                .filter(|r| r.monthly_rent == 0 && r.deal_date >= m12 && r.deal_date < m6)
                .map(|r| r.deposit as f64)
                .collect::<Vec<_>>()),
            med(&mut s12.iter().filter(|t| t.deal_date < m6).map(|t| t.price as f64).collect::<Vec<_>>()),
        );
        let mut months = Vec::new();
        for back in (0..SALE_MONTHS).rev() {
            let start = month_start(today, back);
            let end = month_start(today, back.saturating_sub(1));
            let in_month = |d: NaiveDate| d >= start && (back == 0 || d < end);
            let ms: Vec<f64> = sales.iter().filter(|t| in_month(t.deal_date)).map(|t| t.price as f64).collect();
            let mj: Vec<f64> = leases.iter().filter(|r| r.monthly_rent == 0 && in_month(r.deal_date)).map(|r| r.deposit as f64).collect();
            if ms.is_empty() && mj.is_empty() {
                continue;
            }
            let (sn, jn) = (ms.len() as u32, mj.len() as u32);
            months.push(MonthPt { m: start, sn, sp: med(&mut ms.clone()), jn, jp: med(&mut mj.clone()) });
        }
        areas.push(AreaStat {
            key,
            lo: round1(lo),
            hi: round1(hi),
            n12: s12.len() as u32,
            n_prev: sprev.len() as u32,
            last,
            med12,
            med_prev: prices(&sprev),
            med3: prices(&s3),
            high,
            low,
            sale6,
            jn6: j6.len() as u32,
            jmed6,
            jlast: j6.iter().max_by_key(|r| r.deal_date).map(|r| Deal { d: r.deal_date, p: r.deposit, f: r.floor }),
            wn6: w6.len() as u32,
            wdep6: med(&mut w6.iter().map(|r| r.deposit as f64).collect::<Vec<_>>()),
            wrent6: med(&mut w6.iter().map(|r| r.monthly_rent as f64).collect::<Vec<_>>()),
            ratio,
            ratio_12m: ratio.is_some() && ratio_12m,
            ratio_prev,
            months,
            top: None,
            brokered: None,
            years: Vec::new(),
            quarters: Vec::new(),
            jeonse_quarters: Vec::new(),
        });
    }
    let main = areas
        .iter()
        .max_by_key(|a| (a.n12, a.jn6 + a.wn6, a.n_prev, std::cmp::Reverse(a.key)))
        .filter(|a| a.n12 + a.n_prev + a.jn6 + a.wn6 > 0)
        .map(|a| a.key)
        .or_else(|| areas.first().map(|a| a.key));

    let mut sorted_trades: Vec<&TradeRow> = trades.iter().filter(|t| t.deal_date >= m24).collect();
    sorted_trades.sort_by(|a, b| b.deal_date.cmp(&a.deal_date).then(b.price.cmp(&a.price)));
    let mut sorted_rents = rents.clone();
    sorted_rents.sort_by(|a, b| b.deal_date.cmp(&a.deal_date).then(b.deposit.cmp(&a.deposit)));
    let r12: Vec<&&RentRow> = rents.iter().filter(|r| r.deal_date >= m12).collect();
    let mut raises: Vec<f64> = r12
        .iter()
        .filter(|r| r.renewal && r.monthly_rent == 0 && r.pre_monthly_rent.unwrap_or(0) == 0)
        .filter_map(|r| r.pre_deposit.filter(|p| *p > 0).map(|p| (r.deposit - p) as f64 / p as f64 * 100.0))
        .filter(|v| (-50.0..=100.0).contains(v))
        .collect();
    let build_year = {
        let mut years: Vec<i16> = trades.iter().filter_map(|t| t.build_year).chain(rents.iter().filter_map(|r| r.build_year)).collect();
        years.sort_unstable();
        // The most common year (a later 동 can differ); ties go to the earlier.
        let mut best: Option<(usize, i16)> = None;
        for chunk in years.chunk_by(|a, b| a == b) {
            if best.is_none_or(|(n, _)| chunk.len() > n) {
                best = Some((chunk.len(), chunk[0]));
            }
        }
        best.map(|(_, y)| y)
    };
    Summary {
        v: SUMMARY_VERSION,
        build_year,
        n12: live.iter().filter(|t| t.deal_date >= m12).count() as u32,
        n3: live.iter().filter(|t| t.deal_date >= m3).count() as u32,
        n_prev: live.iter().filter(|t| t.deal_date < m12).count() as u32,
        months12: {
            let mut months: Vec<NaiveDate> = live.iter().filter(|t| t.deal_date >= m12).map(|t| month_start(t.deal_date, 0)).collect();
            months.sort_unstable();
            months.dedup();
            months.len() as u32
        },
        bulk: trades.iter().filter(|t| !t.cancelled && t.deal_date >= m24 && bulk.contains(&t.deal_date)).count() as u32,
        r12: r12.len() as u32,
        j12: r12.iter().filter(|r| r.monthly_rent == 0).count() as u32,
        w12: r12.iter().filter(|r| r.monthly_rent > 0).count() as u32,
        per_pyeong: med(&mut live.iter().filter(|t| t.deal_date >= m12).filter_map(|t| per_pyeong(t.price, t.area)).collect::<Vec<_>>()),
        last_trade: live.iter().map(|t| t.deal_date).max(),
        last_rent: rents.iter().map(|r| r.deal_date).max(),
        areas,
        main,
        trades: sorted_trades
            .iter()
            .map(|t| TradePt {
                d: t.deal_date,
                a: t.area,
                f: t.floor,
                p: t.price,
                c: t.cancelled,
                x: t.direct,
                b: !t.cancelled && bulk.contains(&t.deal_date),
                s: apt_news::posted(t),
            })
            .collect(),
        rents: sorted_rents
            .iter()
            .take(RECENT_RENTS)
            .map(|r| RentPt {
                d: r.deal_date,
                a: r.area,
                f: r.floor,
                dep: r.deposit,
                m: r.monthly_rent,
                rn: r.renewal,
                rr: r.rr_used,
                pd: r.pre_deposit,
                pm: r.pre_monthly_rent,
            })
            .collect(),
        renewals: r12.iter().filter(|r| r.renewal).count() as u32,
        rr_used: r12.iter().filter(|r| r.rr_used).count() as u32,
        raise_n: raises.len() as u32,
        raise_pct: med_f(&mut raises).map(round1),
        rank: None,
        region_per_pyeong: None,
        from: None,
        jeonse_from: None,
    }
}

/// Add the long-term prices of each area: its highest 매매 since `from`, and
/// yearly and quarterly medians when it has deals older than the last 24
/// months. 해제 and bulk days are left out as everywhere else, and 직거래 from
/// the highest and lowest prices: between relatives they are often far off the
/// market, which a median hides but a record does not. `from` is the first
/// month from which on the district is stored without a gap, `jeonse_from` the
/// same for the 전세 medians beside them (None: no more than the last 13 months).
pub fn add_history(s: &mut Summary, deals: &Deals, from: NaiveDate, jeonse_from: Option<NaiveDate>, today: NaiveDate) {
    let recent = month_start(today, SALE_MONTHS - 1);
    if from >= recent {
        return;
    }
    s.from = Some(from);
    s.jeonse_from = jeonse_from;
    let (bulk, bulk_old) = (bulk_dates(&deals.trades), bulk_dates(&deals.old));
    let mut by_area: HashMap<i32, Vec<&TradeRow>> = HashMap::new();
    let old = deals.old.iter().filter(|t| t.deal_date >= from && !bulk_old.contains(&t.deal_date));
    for t in old.chain(deals.trades.iter().filter(|t| !bulk.contains(&t.deal_date))).filter(|t| !t.cancelled) {
        by_area.entry(area_key(t.area)).or_default().push(t);
    }
    let mut jeonse: HashMap<i32, Vec<(NaiveDate, i32)>> = HashMap::new();
    if let Some(from) = jeonse_from {
        let recent = deals.rents.iter().filter(|r| r.monthly_rent == 0).map(|r| (r.deal_date, r.area, r.deposit));
        let all = deals.old_jeonse.iter().map(|j| (j.deal_date, j.area, j.deposit)).chain(recent);
        for (date, area, deposit) in all.filter(|j| j.0 >= from) {
            jeonse.entry(area_key(area)).or_default().push((date, deposit));
        }
    }
    for area in &mut s.areas {
        let Some(sales) = by_area.get(&area.key) else { continue };
        let brokered = without_direct(sales);
        area.brokered = brokered.iter().filter(|t| !t.direct && t.deal_date >= recent).max_by_key(|t| t.deal_date).map(|t| Deal {
            d: t.deal_date,
            p: t.price,
            f: t.floor,
        });
        area.top =
            brokered.iter().max_by_key(|t| (t.price, t.deal_date)).map(|t| TopDeal { d: t.deal_date, p: t.price, f: t.floor, x: t.direct });
        if sales.iter().all(|t| t.deal_date >= recent) {
            continue;
        }
        let mut years: BTreeMap<i32, Vec<&TradeRow>> = BTreeMap::new();
        for t in sales {
            years.entry(t.deal_date.year()).or_default().push(t);
        }
        let quarter = |d: NaiveDate| d.year() * 4 + d.month0() as i32 / 3;
        let leases = jeonse.get(&area.key).map(Vec::as_slice).unwrap_or_default();
        area.quarters = medians(sales.iter().map(|t| (quarter(t.deal_date), t.price)));
        area.jeonse_quarters = medians(leases.iter().map(|(d, deposit)| (quarter(*d), *deposit)));
        let stored = |year: i32| jeonse_from.is_some_and(|from| year > from.year() || (year == from.year() && from.month() == 1));
        let by_year: HashMap<i32, i32> = medians(leases.iter().map(|(d, deposit)| (d.year(), *deposit))).into_iter().collect();
        area.years = years
            .into_iter()
            .filter_map(|(y, sales)| {
                let prices = || without_direct(&sales).into_iter().map(|t| t.price);
                Some(YearPt {
                    y,
                    n: sales.len() as u32,
                    p: med(&mut sales.iter().map(|t| t.price as f64).collect::<Vec<_>>())?,
                    h: prices().max()?,
                    l: prices().min()?,
                    j: by_year.get(&y).copied().filter(|_| stored(y)),
                })
            })
            .collect();
    }
}

/// Median price per period, oldest first.
fn medians(prices: impl Iterator<Item = (i32, i32)>) -> Vec<(i32, i32)> {
    let mut periods: BTreeMap<i32, Vec<f64>> = BTreeMap::new();
    for (period, price) in prices {
        periods.entry(period).or_default().push(price as f64);
    }
    periods.into_iter().filter_map(|(period, mut prices)| Some((period, med(&mut prices)?))).collect()
}

/// The brokered deals of `sales`, or all of them when every one is a 직거래.
fn without_direct<'a>(sales: &[&'a TradeRow]) -> Vec<&'a TradeRow> {
    let brokered: Vec<&TradeRow> = sales.iter().copied().filter(|t| !t.direct).collect();
    if brokered.is_empty() { sales.to_vec() } else { brokered }
}

/// First month with a deal from which on every month up to the newest of
/// `stored` (newest first, with its number of deals) is there.
pub fn without_gap(stored: &[(NaiveDate, i32)]) -> Option<NaiveDate> {
    let mut from = None;
    let mut next = stored.first()?.0;
    for (month, deals) in stored {
        if *month != next {
            break;
        }
        if *deals > 0 {
            from = Some(*month);
        }
        next = month_start(*month, 1);
    }
    from
}

/// Fill each summary's place by price per 3.3㎡ among the district's
/// complexes with enough trades, and the district's median over all deals.
pub fn rank(summaries: &mut [Summary], region_per_pyeong: Option<i32>) {
    let mut prices: Vec<i32> = summaries.iter().filter(|s| s.n12 >= RANK_MIN_TRADES).filter_map(|s| s.per_pyeong).collect::<Vec<_>>();
    prices.sort_unstable_by(|a, b| b.cmp(a));
    let total = prices.len() as u32;
    for s in summaries.iter_mut() {
        s.region_per_pyeong = region_per_pyeong;
        s.rank = match s.per_pyeong {
            Some(p) if s.n12 >= RANK_MIN_TRADES => prices.iter().position(|v| *v == p).map(|i| (i as u32 + 1, total)),
            _ => None,
        };
    }
}

fn num(d: &Decimal) -> f64 {
    d.to_string().parse().unwrap_or(0.0)
}

/// Summarize one 시군구 and store it; returns the number of complexes.
pub async fn build_region(db: &PgPool, code: &str, today: NaiveDate) -> anyhow::Result<usize> {
    let (recent, recent_rents) = (month_start(today, SALE_MONTHS - 1), month_start(today, RENT_MONTHS - 1));
    let stored: Vec<(NaiveDate, i32)> = sqlx::query_as(
        "SELECT deal_month, trades FROM projects_apttrade_month WHERE region_code = $1 AND deal_month >= $2 ORDER BY deal_month DESC",
    )
    .bind(code)
    .bind(apt_trade::HISTORY_FROM)
    .fetch_all(db)
    .await?;
    let from = without_gap(&stored).unwrap_or(recent);
    let stored: Vec<(NaiveDate, i32)> = sqlx::query_as(
        "SELECT deal_month, contracts FROM projects_aptrent_month WHERE region_code = $1 AND deal_month >= $2 ORDER BY deal_month DESC",
    )
    .bind(code)
    .bind(apt_rent::HISTORY_FROM)
    .fetch_all(db)
    .await?;
    let jeonse_from = without_gap(&stored).filter(|from| *from < recent_rents);
    let old_jeonse: Vec<(NaiveDate, String, String, String, Decimal, i32)> = sqlx::query_as(
        "SELECT deal_date, apt_name, dong, jibun, area, deposit
         FROM projects_aptrent WHERE region_code = $1 AND deal_date >= $2 AND deal_date < $3 AND monthly_rent = 0",
    )
    .bind(code)
    .bind(jeonse_from.unwrap_or(recent_rents))
    .bind(recent_rents)
    .fetch_all(db)
    .await?;
    #[allow(clippy::type_complexity)]
    let trades: Vec<(NaiveDate, String, String, String, Decimal, Option<i16>, i32, Option<i16>, bool, bool, Option<NaiveDate>)> =
        sqlx::query_as(
            "SELECT deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct, first_seen
         FROM projects_apttrade WHERE region_code = $1 AND deal_date >= $2",
        )
        .bind(code)
        .bind(from.min(recent))
        .fetch_all(db)
        .await?;
    #[allow(clippy::type_complexity)]
    let rents: Vec<(
        NaiveDate,
        String,
        String,
        String,
        Decimal,
        Option<i16>,
        i32,
        i32,
        Option<i16>,
        bool,
        bool,
        Option<i32>,
        Option<i32>,
    )> = sqlx::query_as(
        "SELECT deal_date, apt_name, dong, jibun, area, floor, deposit, monthly_rent, build_year, renewal, rr_used, pre_deposit,
                pre_monthly_rent
         FROM projects_aptrent WHERE region_code = $1 AND deal_date >= $2",
    )
    .bind(code)
    .bind(recent_rents)
    .fetch_all(db)
    .await?;
    let trades: Vec<TradeRow> = trades
        .into_iter()
        .map(|(deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct, first_seen)| TradeRow {
            deal_date,
            apt_name,
            dong,
            jibun,
            area: num(&area),
            floor,
            price,
            build_year,
            cancelled,
            direct,
            first_seen,
        })
        .collect();
    let rents: Vec<RentRow> = rents
        .into_iter()
        .map(|(deal_date, apt_name, dong, jibun, area, floor, deposit, monthly_rent, build_year, renewal, rr_used, pd, pm)| RentRow {
            deal_date,
            apt_name,
            dong,
            jibun,
            area: num(&area),
            floor,
            deposit,
            monthly_rent,
            build_year,
            renewal,
            rr_used,
            pre_deposit: pd,
            pre_monthly_rent: pm,
        })
        .collect();
    let m12 = month_start(today, 11);
    let (trades, old): (Vec<TradeRow>, Vec<TradeRow>) = trades.into_iter().partition(|t| t.deal_date >= recent);
    let old_jeonse = old_jeonse
        .into_iter()
        .map(|(deal_date, apt_name, dong, jibun, area, deposit)| JeonseRow { deal_date, apt_name, dong, jibun, area: num(&area), deposit })
        .collect();
    let groups = group(trades, rents, old, old_jeonse);
    // The district's median over every complex's deals, bulk days left out.
    let mut district: Vec<f64> = Vec::new();
    for deals in groups.values() {
        let bulk = bulk_dates(&deals.trades);
        district.extend(
            deals
                .trades
                .iter()
                .filter(|t| !t.cancelled && t.deal_date >= m12 && !bulk.contains(&t.deal_date))
                .filter_map(|t| per_pyeong(t.price, t.area)),
        );
    }
    let region_per_pyeong = med(&mut district);
    let keys: Vec<Key> = groups.keys().cloned().collect();
    let mut summaries: Vec<Summary> = groups
        .values()
        .map(|deals| {
            let mut s = summarize(&deals.trades, &deals.rents, today);
            add_history(&mut s, deals, from, jeonse_from, today);
            s
        })
        .collect();
    rank(&mut summaries, region_per_pyeong);
    let news: Vec<(&Key, apt_news::News)> =
        groups.iter().flat_map(|(key, deals)| apt_news::news(deals, from, today).into_iter().map(move |n| (key, n))).collect();
    let main_ratio = |s: &Summary| -> Option<Decimal> {
        let area = s.areas.iter().find(|a| Some(a.key) == s.main)?;
        area.ratio.and_then(|r| Decimal::try_from(r).ok()).map(|d| d.round_dp(1))
    };
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO projects_aptcomplex (region_code, dong, jibun, apt_name, build_year, trades_12m, trades_3m, rents_12m,
           median_pyeong, jeonse_ratio, last_deal, summary, months_12m, changed_at)
         SELECT $1, d, j, n, y, t12, t3, r12, pp, jr, ld, s, m12, now()
         FROM UNNEST($2::text[], $3::text[], $4::text[], $5::int2[], $6::int4[], $7::int4[], $8::int4[], $9::int4[], $10::numeric[],
                     $11::date[], $12::jsonb[], $13::int2[]) AS x(d, j, n, y, t12, t3, r12, pp, jr, ld, s, m12)
         ON CONFLICT (region_code, dong, jibun, apt_name) DO UPDATE SET build_year = EXCLUDED.build_year,
           trades_12m = EXCLUDED.trades_12m, trades_3m = EXCLUDED.trades_3m, rents_12m = EXCLUDED.rents_12m,
           median_pyeong = EXCLUDED.median_pyeong, jeonse_ratio = EXCLUDED.jeonse_ratio, last_deal = EXCLUDED.last_deal,
           summary = EXCLUDED.summary, months_12m = EXCLUDED.months_12m, changed_at = now()
         WHERE projects_aptcomplex.summary IS DISTINCT FROM EXCLUDED.summary",
    )
    .bind(code)
    .bind(keys.iter().map(|k| crate::util::truncate_chars(&k.0, 60)).collect::<Vec<_>>())
    .bind(keys.iter().map(|k| crate::util::truncate_chars(&k.1, 40)).collect::<Vec<_>>())
    .bind(keys.iter().map(|k| crate::util::truncate_chars(&k.2, 200)).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| s.build_year).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| s.n12 as i32).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| s.n3 as i32).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| s.r12 as i32).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| s.per_pyeong).collect::<Vec<_>>())
    .bind(summaries.iter().map(main_ratio).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| s.last_trade.max(s.last_rent)).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| serde_json::to_value(s).unwrap_or_default()).collect::<Vec<_>>())
    .bind(summaries.iter().map(|s| s.months12 as i16).collect::<Vec<_>>())
    .execute(&mut *tx)
    .await?;
    // Complexes of this district with no deal left in the windows.
    sqlx::query(
        "UPDATE projects_aptcomplex c SET summary = NULL, trades_12m = 0, trades_3m = 0, rents_12m = 0, months_12m = 0, median_pyeong = NULL,
           jeonse_ratio = NULL, indexed = false, changed_at = now()
         WHERE c.region_code = $1 AND c.summary IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM UNNEST($2::text[], $3::text[], $4::text[]) AS k(d, j, n)
                           WHERE k.d = c.dong AND k.j = c.jibun AND k.n = c.apt_name)",
    )
    .bind(code)
    .bind(keys.iter().map(|k| crate::util::truncate_chars(&k.0, 60)).collect::<Vec<_>>())
    .bind(keys.iter().map(|k| crate::util::truncate_chars(&k.1, 40)).collect::<Vec<_>>())
    .bind(keys.iter().map(|k| crate::util::truncate_chars(&k.2, 200)).collect::<Vec<_>>())
    .execute(&mut *tx)
    .await?;
    apt_news::save(&mut tx, code, &news, from).await?;
    tx.commit().await?;
    Ok(keys.len())
}

/// Choose the indexable complexes (see the module comment).
pub async fn update_index(db: &PgPool) -> anyhow::Result<()> {
    sqlx::query(
        "WITH top AS (
           SELECT c.id FROM projects_aptcomplex c JOIN projects_region r ON r.code = c.region_code AND r.active
           WHERE c.summary IS NOT NULL AND c.trades_12m >= $1 AND c.months_12m >= $4
           ORDER BY c.trades_12m DESC, c.months_12m DESC, c.rents_12m DESC, c.id LIMIT $2),
         keep AS (
           SELECT c.id FROM projects_aptcomplex c JOIN projects_region r ON r.code = c.region_code AND r.active
           WHERE c.indexed AND c.summary IS NOT NULL AND c.trades_12m >= $3 AND c.months_12m >= $5),
         want AS (SELECT id FROM top UNION SELECT id FROM keep)
         UPDATE projects_aptcomplex c SET indexed = (c.id IN (SELECT id FROM want))
         WHERE c.indexed IS DISTINCT FROM (c.id IN (SELECT id FROM want))",
    )
    .bind(INDEX_MIN_TRADES)
    .bind(INDEX_LIMIT)
    .bind(KEEP_MIN_TRADES)
    .bind(INDEX_MIN_MONTHS)
    .bind(KEEP_MIN_MONTHS)
    .execute(db)
    .await?;
    Ok(())
}

/// Summarize every current 시군구 as of `today`, then pick the indexed set.
pub async fn build_all(db: &PgPool, today: NaiveDate) -> anyhow::Result<(usize, usize)> {
    let regions: Vec<(String,)> = sqlx::query_as("SELECT code FROM projects_region WHERE active ORDER BY code").fetch_all(db).await?;
    let mut complexes = 0;
    for (code,) in &regions {
        complexes += build_region(db, code, today).await?;
    }
    update_index(db).await?;
    apt_news::prune(db).await?;
    Ok((regions.len(), complexes))
}

/// sync_apt_complexes.
pub async fn sync(db: &PgPool) -> anyhow::Result<()> {
    let (regions, complexes) = build_all(db, crate::util::today_kst()).await?;
    let (indexed,): (i64,) = sqlx::query_as("SELECT count(*) FROM projects_aptcomplex WHERE indexed").fetch_one(db).await?;
    println!("Summarized {complexes} apartment complex(es) in {regions} district(s); {indexed} indexed.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn trade(date: &str, name: &str, jibun: &str, area: f64, price: i32) -> TradeRow {
        TradeRow {
            deal_date: d(date),
            apt_name: name.into(),
            dong: "대치동".into(),
            jibun: jibun.into(),
            area,
            floor: Some(5),
            price,
            build_year: Some(1979),
            cancelled: false,
            direct: false,
            first_seen: None,
        }
    }

    fn rent(date: &str, name: &str, jibun: &str, area: f64, deposit: i32, monthly: i32) -> RentRow {
        RentRow {
            deal_date: d(date),
            apt_name: name.into(),
            dong: "대치동".into(),
            jibun: jibun.into(),
            area,
            floor: Some(3),
            deposit,
            monthly_rent: monthly,
            build_year: Some(1979),
            renewal: false,
            rr_used: false,
            pre_deposit: None,
            pre_monthly_rent: None,
        }
    }

    #[test]
    fn groups_rows_without_jibun() {
        let trades = vec![trade("2026-11-02", "은마", "316", 84.43, 280000), trade("2026-11-03", "은마", "", 76.79, 250000)];
        let rents = vec![rent("2026-11-04", "은마", "", 84.43, 70000, 0), rent("2026-11-05", "쌍용", "", 84.0, 50000, 0)];
        // Old deals join a complex that is there, and make no new one.
        let old = vec![trade("2018-05-02", "은마", "316", 84.43, 130000), trade("2018-05-02", "개포주공1단지", "141", 50.0, 150000)];
        let lease = |name: &str, jibun: &str| JeonseRow {
            deal_date: d("2018-05-02"),
            apt_name: name.into(),
            dong: "대치동".into(),
            jibun: jibun.into(),
            area: 84.43,
            deposit: 40000,
        };
        let g = group(trades, rents, old, vec![lease("은마", ""), lease("개포주공1단지", "141")]);
        assert_eq!(g.len(), 2);
        let eunma = &g[&("대치동".to_string(), "316".to_string(), "은마".to_string())];
        assert_eq!((eunma.trades.len(), eunma.rents.len(), eunma.old.len(), eunma.old_jeonse.len()), (2, 1, 1, 1));
        assert!(g.contains_key(&("대치동".to_string(), String::new(), "쌍용".to_string())));
    }

    #[test]
    fn summarizes_a_complex() {
        let today = d("2026-12-17");
        let mut trades = vec![
            trade("2026-12-03", "은마", "316", 84.43, 290000),
            trade("2026-10-10", "은마", "316", 84.97, 270000),
            trade("2026-03-01", "은마", "316", 84.43, 250000),
            trade("2025-06-01", "은마", "316", 84.43, 220000),
            trade("2026-11-20", "은마", "316", 76.79, 240000),
        ];
        let mut cancelled = trade("2026-11-25", "은마", "316", 84.43, 400000);
        cancelled.cancelled = true;
        trades.push(cancelled);
        let mut renewal = rent("2026-11-01", "은마", "316", 84.43, 84000, 0);
        renewal.renewal = true;
        renewal.rr_used = true;
        renewal.pre_deposit = Some(80000);
        let rents = vec![rent("2026-12-01", "은마", "316", 84.43, 90000, 0), renewal, rent("2026-09-01", "은마", "316", 84.43, 30000, 250)];
        let s = summarize(&trades, &rents, today);
        assert_eq!((s.n12, s.n3, s.n_prev, s.r12, s.j12, s.w12), (4, 3, 1, 3, 2, 1));
        assert_eq!(s.build_year, Some(1979));
        assert_eq!(s.main, Some(84));
        assert_eq!(s.areas.len(), 2);
        let a = &s.areas[1];
        assert_eq!((a.key, a.lo, a.hi, a.n12, a.n_prev), (84, 84.4, 85.0, 3, 1));
        assert_eq!(a.last, Some(Deal { d: d("2026-12-03"), p: 290000, f: Some(5) }));
        assert_eq!((a.med12, a.med_prev, a.sale6, a.med3), (Some(270000), Some(220000), Some(280000), Some(280000)));
        assert_eq!(a.high.as_ref().map(|h| h.p), Some(290000));
        assert_eq!(a.low.as_ref().map(|h| h.p), Some(250000));
        // 전세 median 87,000 over 매매 median 280,000 (6 months).
        assert_eq!((a.jn6, a.jmed6, a.ratio, a.ratio_12m), (2, Some(87000), Some(31.1), false));
        assert_eq!((a.wn6, a.wdep6, a.wrent6), (1, Some(30000), Some(250)));
        assert_eq!(a.months.first().map(|m| m.m), Some(d("2025-06-01")));
        let dec = a.months.last().unwrap();
        assert_eq!((dec.m, dec.sn, dec.sp, dec.jn, dec.jp), (d("2026-12-01"), 1, Some(290000), 1, Some(90000)));
        // The cancelled deal is listed but not counted.
        assert_eq!(s.trades.len(), 6);
        assert!(s.trades[1].c);
        assert_eq!(s.last_trade, Some(d("2026-12-03")));
        assert_eq!((s.renewals, s.rr_used, s.raise_n, s.raise_pct), (1, 1, 1, Some(5.0)));
        // 270,000 / (84.97 / 3.3058) etc.: median of four prices per 3.3㎡.
        assert!(s.per_pyeong.unwrap() > 9000);
    }

    #[test]
    fn adds_long_term_prices() {
        let today = d("2026-12-17");
        let mut deals = Deals {
            trades: vec![
                trade("2026-12-03", "은마", "316", 84.43, 280000),
                trade("2025-03-01", "은마", "316", 84.43, 240000),
                trade("2025-03-01", "은마", "316", 59.9, 170000),
            ],
            rents: vec![],
            old_jeonse: vec![],
            old: vec![
                trade("2016-11-30", "은마", "316", 84.43, 990000), // before `from`
                trade("2017-01-05", "은마", "316", 84.43, 120000),
                trade("2017-03-05", "은마", "316", 84.97, 140000),
                trade("2021-10-02", "은마", "316", 84.43, 290000),
                trade("2021-11-02", "은마", "316", 84.43, 290000),
                trade("2021-11-03", "은마", "316", 84.43, 400000),
            ],
        };
        deals.old[5].cancelled = true;
        // A bulk day does not set the record.
        deals.old.extend((0..12).map(|_| trade("2022-01-10", "은마", "316", 84.43, 300000)));
        let mut s = summarize(&deals.trades, &deals.rents, today);
        let before = s.clone();
        add_history(&mut s, &deals, d("2025-01-01"), None, today);
        assert_eq!(s, before, "nothing older than two years is stored yet");

        add_history(&mut s, &deals, d("2016-12-01"), None, today);
        assert_eq!(s.from, Some(d("2016-12-01")));
        let a = s.areas.iter().find(|a| a.key == 84).unwrap();
        // The later of two equal prices.
        assert_eq!(a.top, Some(TopDeal { d: d("2021-11-02"), p: 290000, f: Some(5), x: false }));
        let year = |y, n, p, h, l| YearPt { y, n, p, h, l, j: None };
        assert_eq!(
            a.years,
            [
                year(2017, 2, 130000, 140000, 120000),
                year(2021, 2, 290000, 290000, 290000),
                year(2025, 1, 240000, 240000, 240000),
                year(2026, 1, 280000, 280000, 280000)
            ]
        );
        assert_eq!(a.quarters, [(2017 * 4, 130000), (2021 * 4 + 3, 290000), (2025 * 4, 240000), (2026 * 4 + 3, 280000)]);
        assert_eq!(a.brokered.as_ref().map(|t| t.p), Some(280000));
        // Only recent deals: the highest price, no yearly table.
        let small = s.areas.iter().find(|a| a.key == 59).unwrap();
        assert_eq!((small.top.as_ref().map(|t| t.p), small.years.len(), small.quarters.len()), (Some(170000), 0, 0));
        // The two-year figures are the same as without the history.
        s.from = None;
        for a in &mut s.areas {
            (a.top, a.brokered, a.years, a.quarters) = (None, None, vec![], vec![]);
        }
        assert_eq!(s, before);

        // 직거래 count in the median, but set no record, no yearly high or
        // low, and are not what the record is compared with.
        for (date, price) in [("2021-12-01", 500000), ("2021-12-02", 100000), ("2026-12-10", 150000)] {
            let direct = TradeRow { direct: true, ..trade(date, "은마", "316", 84.43, price) };
            if date < "2025" { deals.old.push(direct) } else { deals.trades.push(direct) }
        }
        deals.trades[2].direct = true;
        let mut s = summarize(&deals.trades, &deals.rents, today);
        add_history(&mut s, &deals, d("2016-12-01"), None, today);
        let a = s.areas.iter().find(|a| a.key == 84).unwrap();
        assert_eq!((a.last.as_ref().unwrap().p, a.brokered.as_ref().unwrap().p, a.top.as_ref().unwrap().p), (150000, 280000, 290000));
        assert_eq!(a.years[1], year(2021, 4, 290000, 290000, 290000));
        // Nothing but a 직거래: it is shown as one, with nothing to compare.
        let small = s.areas.iter().find(|a| a.key == 59).unwrap();
        assert!(small.top.as_ref().unwrap().x && small.brokered.is_none());

        assert_eq!(without_gap(&[]), None);
        let stored = [(d("2026-12-01"), 3), (d("2026-11-01"), 0), (d("2026-10-01"), 1), (d("2026-08-01"), 2)];
        assert_eq!(without_gap(&stored), Some(d("2026-10-01")));
        // Read, but without a deal: the period does not start there.
        assert_eq!(without_gap(&stored[..2]), Some(d("2026-12-01")));
        assert_eq!(without_gap(&stored[1..2]), None);
    }

    #[test]
    fn adds_yearly_jeonse() {
        let today = d("2026-12-17");
        let lease = |date: &str, area, deposit| JeonseRow {
            deal_date: d(date),
            apt_name: "은마".into(),
            dong: "대치동".into(),
            jibun: "316".into(),
            area,
            deposit,
        };
        let deals = Deals {
            trades: vec![trade("2026-12-03", "은마", "316", 84.43, 280000)],
            old: vec![
                trade("2010-03-05", "은마", "316", 84.43, 100000),
                trade("2017-03-05", "은마", "316", 84.43, 120000),
                trade("2018-03-05", "은마", "316", 84.43, 140000),
            ],
            rents: vec![rent("2026-10-04", "은마", "316", 84.43, 90000, 0), rent("2026-10-05", "은마", "316", 84.43, 20000, 150)],
            old_jeonse: vec![
                lease("2017-02-01", 84.43, 50000), // before the first month without a gap
                lease("2017-06-01", 84.43, 60000),
                lease("2018-02-01", 84.97, 64000),
                lease("2018-03-01", 84.43, 66000),
                lease("2018-03-01", 59.9, 30000),
            ],
        };
        let built = |rent_from: Option<&str>| {
            let mut s = summarize(&deals.trades, &deals.rents, today);
            add_history(&mut s, &deals, d("2006-01-01"), rent_from.map(d), today);
            let area = s.areas.iter().find(|a| a.key == 84).unwrap().clone();
            (s.jeonse_from, area.years.iter().map(|y| (y.y, y.j)).collect::<Vec<_>>(), area.jeonse_quarters)
        };
        let (from, years, quarters) = built(Some("2017-05-01"));
        assert_eq!(from, Some(d("2017-05-01")));
        // 2010: no contracts published yet; 2017: stored only in part.
        // 월세 is not a 전세 price.
        assert_eq!(years, [(2010, None), (2017, None), (2018, Some(65000)), (2026, Some(90000))]);
        assert_eq!(quarters, [(2017 * 4 + 1, 60000), (2018 * 4, 65000), (2026 * 4 + 3, 90000)]);
        // Only the last 13 months are stored: nothing to add.
        let (from, years, quarters) = built(None);
        assert!(from.is_none() && years.iter().all(|y| y.1.is_none()) && quarters.is_empty());
    }

    #[test]
    fn finds_bulk_days() {
        let today = d("2026-12-17");
        let mut trades: Vec<TradeRow> = Vec::new();
        // A normal busy day: 6 brokered deals at different prices.
        for i in 0..6 {
            trades.push(trade("2026-11-02", "x", "1", 84.0, 200000 + i * 1000));
        }
        // 5 deals, mostly 직거래.
        for i in 0..5 {
            let mut t = trade("2026-11-03", "x", "1", 84.0, 190000 + i * 1000);
            t.direct = i < 3;
            trades.push(t);
        }
        // 5 deals, three at one price.
        for i in 0..5 {
            trades.push(trade("2026-11-04", "x", "1", 84.0, if i < 3 { 150000 } else { 151000 + i }));
        }
        // 12 brokered deals at different prices (a developer's batch).
        for i in 0..12 {
            trades.push(trade("2026-10-08", "x", "1", 84.0, 100000 + i * 10));
        }
        let bulk = bulk_dates(&trades);
        assert!(!bulk.contains(&d("2026-11-02")));
        assert!(bulk.contains(&d("2026-11-03")) && bulk.contains(&d("2026-11-04")) && bulk.contains(&d("2026-10-08")));
        let s = summarize(&trades, &[], today);
        assert_eq!((s.n12, s.bulk, s.months12), (6, 22, 1));
        assert_eq!(s.areas[0].med12, Some(202500));
        assert_eq!(s.trades.iter().filter(|t| t.b).count(), 22);
    }

    #[test]
    fn falls_back_to_a_year_of_sales_for_the_ratio() {
        let today = d("2026-12-17");
        let trades = vec![trade("2026-02-01", "은마", "316", 84.43, 200000)];
        let rents = vec![rent("2026-12-01", "은마", "316", 84.43, 100000, 0)];
        let s = summarize(&trades, &rents, today);
        assert_eq!((s.areas[0].ratio, s.areas[0].ratio_12m), (Some(50.0), true));
    }

    #[test]
    fn ranks_by_price_per_pyeong() {
        let today = d("2026-12-17");
        let mk = |price: i32, n: usize| {
            let trades: Vec<TradeRow> = (0..n).map(|_| trade("2026-11-01", "x", "1", 84.0, price)).collect();
            summarize(&trades, &[], today)
        };
        let mut list = vec![mk(100000, 3), mk(300000, 3), mk(500000, 1)];
        rank(&mut list, Some(5000));
        assert_eq!(list[0].rank, Some((2, 2)));
        assert_eq!(list[1].rank, Some((1, 2)));
        assert_eq!(list[2].rank, None);
        assert_eq!(list[2].region_per_pyeong, Some(5000));
    }
}
