//! 새로 올라온 실거래: which 매매 of a complex are new, for the 내 관심 아파트
//! page. Runs inside `sync_apt_complexes` ([`super::apt_complex`]), which
//! already has every deal of a 시군구 in memory, and fills `projects_aptnews`.
//!
//! A deal is new on the day the trade job first saw it (`first_seen`), not on
//! its contract day: contracts are filed up to 30 days later. Only brokered
//! deals are news; 직거래, 해제 and bulk days are left out as they are from
//! record prices on the complex pages.

use std::collections::{BTreeMap, HashSet};

use chrono::{Duration, NaiveDate};
use sqlx::{PgPool, Postgres, Transaction};

use super::apt_complex::{Deals, Key, TradeRow, area_key, bulk_dates};
use super::apt_trade::month_start;

/// Days of news kept: the week of the record list.
pub const NEWS_DAYS: i64 = 7;
/// A deal first seen this long after its contract is a late correction of an
/// old month, not news.
const MAX_FILING_DAYS: i64 = 90;
/// Earlier brokered deals an area needs before a price counts as a record,
/// at least one of them in the last 12 months.
const RECORD_MIN_DEALS: usize = 5;
/// A record further above the last one than this is taken for a wrong price
/// or a different kind of unit.
const RECORD_MAX_RAISE: f64 = 0.5;

/// A new 매매. Prices in 만원.
#[derive(Debug, Clone, PartialEq)]
pub struct News {
    pub first_seen: NaiveDate,
    pub deal_date: NaiveDate,
    pub area: f64,
    pub floor: Option<i16>,
    pub price: i32,
    /// The brokered deal before it in the same area, within the listed months.
    pub prev: Option<(i32, NaiveDate)>,
    /// The record it broke.
    pub top: Option<(i32, NaiveDate)>,
}

/// The day a deal was first seen, unless it is a late correction.
pub fn posted(t: &TradeRow) -> Option<NaiveDate> {
    t.first_seen.filter(|seen| (*seen - t.deal_date).num_days() <= MAX_FILING_DAYS)
}

/// The deals of one complex first seen in the last [`NEWS_DAYS`], and for the
/// highest of each area whether it is a record since `from` (the first month
/// stored without a gap).
pub fn news(deals: &Deals, from: NaiveDate, today: NaiveDate) -> Vec<News> {
    let since = today - Duration::days(NEWS_DAYS - 1);
    let is_new = |t: &TradeRow| posted(t).is_some_and(|seen| seen >= since);
    if !deals.trades.iter().any(is_new) {
        return Vec::new();
    }
    let brokered = |rows: &'_ [TradeRow]| -> Vec<TradeRow> {
        let bulk: HashSet<NaiveDate> = bulk_dates(rows);
        rows.iter().filter(|t| !t.cancelled && !t.direct && !bulk.contains(&t.deal_date)).cloned().collect()
    };
    let (recent, old) = (brokered(&deals.trades), brokered(&deals.old));
    let mut areas: BTreeMap<i32, Vec<&TradeRow>> = BTreeMap::new();
    for t in &recent {
        areas.entry(area_key(t.area)).or_default().push(t);
    }
    let mut out = Vec::new();
    for (key, sales) in areas {
        let fresh: Vec<&TradeRow> = sales.iter().copied().filter(|t| is_new(t)).collect();
        let Some(best) = fresh.iter().copied().max_by_key(|t| (t.price, t.deal_date)) else { continue };
        let before: Vec<&TradeRow> = sales
            .iter()
            .copied()
            .filter(|t| !is_new(t))
            .chain(old.iter().filter(|t| area_key(t.area) == key && t.deal_date >= from))
            .collect();
        let record = before.iter().max_by_key(|t| (t.price, t.deal_date)).filter(|top| {
            before.len() >= RECORD_MIN_DEALS
                && before.iter().any(|t| t.deal_date >= month_start(today, 11))
                && best.price > top.price
                && f64::from(best.price - top.price) <= f64::from(top.price) * RECORD_MAX_RAISE
        });
        for t in &fresh {
            let prev = sales.iter().filter(|p| p.deal_date < t.deal_date).max_by_key(|p| (p.deal_date, p.price));
            out.push(News {
                first_seen: t.first_seen.unwrap_or(today),
                deal_date: t.deal_date,
                area: t.area,
                floor: t.floor,
                price: t.price,
                prev: prev.map(|p| (p.price, p.deal_date)),
                top: record.filter(|_| std::ptr::eq(*t, best)).map(|p| (p.price, p.deal_date)),
            });
        }
    }
    out
}

/// Replace a 시군구's news. The complexes must be stored already.
pub async fn save(tx: &mut Transaction<'_, Postgres>, code: &str, news: &[(&Key, News)], from: NaiveDate) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM projects_aptnews WHERE region_code = $1").bind(code).execute(&mut **tx).await?;
    if news.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO projects_aptnews (complex_id, region_code, first_seen, deal_date, area, floor, price, prev_price, prev_date,
           top_price, top_date, top_from)
         SELECT c.id, $1, x.seen, x.deal, x.area::numeric, x.floor, x.price, x.pp, x.pd, x.tp, x.td, CASE WHEN x.tp IS NOT NULL THEN $14::date END
         FROM UNNEST($2::text[], $3::text[], $4::text[], $5::date[], $6::date[], $7::float8[], $8::int2[], $9::int4[], $10::int4[],
                     $11::date[], $12::int4[], $13::date[]) AS x(dong, jibun, name, seen, deal, area, floor, price, pp, pd, tp, td)
         JOIN projects_aptcomplex c ON c.region_code = $1 AND c.dong = x.dong AND c.jibun = x.jibun AND c.apt_name = x.name",
    )
    .bind(code)
    .bind(news.iter().map(|(k, _)| crate::util::truncate_chars(&k.0, 60)).collect::<Vec<_>>())
    .bind(news.iter().map(|(k, _)| crate::util::truncate_chars(&k.1, 40)).collect::<Vec<_>>())
    .bind(news.iter().map(|(k, _)| crate::util::truncate_chars(&k.2, 200)).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.first_seen).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.deal_date).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.area).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.floor).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.price).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.prev.map(|p| p.0)).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.prev.map(|p| p.1)).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.top.map(|p| p.0)).collect::<Vec<_>>())
    .bind(news.iter().map(|(_, n)| n.top.map(|p| p.1)).collect::<Vec<_>>())
    .bind(from)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Drop the news of 시군구 codes no longer in use.
pub async fn prune(db: &PgPool) -> sqlx::Result<()> {
    sqlx::query(
        "DELETE FROM projects_aptnews n WHERE NOT EXISTS (SELECT 1 FROM projects_region r WHERE r.code = n.region_code AND r.active)",
    )
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn sale(date: &str, price: i32, seen: Option<&str>) -> TradeRow {
        TradeRow {
            deal_date: d(date),
            apt_name: "은마".into(),
            dong: "대치동".into(),
            jibun: "316".into(),
            area: 84.43,
            floor: Some(5),
            price,
            build_year: Some(1979),
            cancelled: false,
            direct: false,
            first_seen: seen.map(d),
        }
    }

    fn earlier() -> Vec<TradeRow> {
        ["2025-03-02", "2025-08-02", "2026-02-02", "2026-06-02", "2026-11-02"]
            .iter()
            .enumerate()
            .map(|(i, date)| sale(date, 200000 + i as i32 * 1000, None))
            .collect()
    }

    fn run(trades: Vec<TradeRow>, old: Vec<TradeRow>) -> Vec<News> {
        news(&Deals { trades, rents: Vec::new(), old, old_jeonse: Vec::new() }, d("2016-12-01"), d("2026-12-23"))
    }

    #[test]
    fn finds_new_deals_and_records() {
        let mut trades = earlier();
        trades.push(sale("2026-12-10", 210000, Some("2026-12-23")));
        trades.push(sale("2026-12-12", 205000, Some("2026-12-20")));
        let mut out = run(trades.clone(), Vec::new());
        out.sort_by_key(|n| n.deal_date);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].prev, out[0].top), (Some((204000, d("2026-11-02"))), Some((204000, d("2026-11-02")))));
        // Not the record of the week, and compared with the new deal before it.
        assert_eq!((out[1].prev, out[1].top), (Some((210000, d("2026-12-10"))), None));
        // An older, higher price keeps the record; one from before the gap does not.
        let peak = run(trades.clone(), vec![sale("2021-09-01", 260000, None)]);
        assert!(peak.iter().all(|n| n.top.is_none()));
        let unknown = run(trades, vec![sale("2016-09-01", 260000, None)]);
        assert_eq!(unknown.iter().filter(|n| n.top.is_some()).count(), 1);
    }

    #[test]
    fn leaves_out_what_is_not_news() {
        let with = |t: TradeRow| run([earlier(), vec![t]].concat(), Vec::new());
        let new = sale("2026-12-10", 210000, Some("2026-12-23"));
        assert!(with(TradeRow { direct: true, ..new.clone() }).is_empty());
        assert!(with(TradeRow { cancelled: true, ..new.clone() }).is_empty());
        assert!(with(TradeRow { first_seen: Some(d("2026-12-16")), ..new.clone() }).is_empty(), "over a week ago");
        assert!(with(TradeRow { deal_date: d("2026-07-01"), ..new.clone() }).is_empty(), "late correction");
        // A price typed wrong is listed but is no record.
        let typo = with(TradeRow { price: 2100000, ..new.clone() });
        assert_eq!((typo.len(), typo[0].top), (1, None));
        // Too few earlier deals to speak of a record.
        let thin = run(vec![sale("2026-11-02", 200000, None), new], Vec::new());
        assert_eq!((thin[0].prev.is_some(), thin[0].top), (true, None));
    }
}
