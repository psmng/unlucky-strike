//! Market pages from series stored by `jobs::stock_index`, `jobs::us_feeds` and
//! `jobs::gold`:
//! /projects/stock-index/ (KOSPI and KOSDAQ), /projects/stock-index/<index>/
//! /projects/oil-price/ (WTI and Brent, also in won per liter) and
//! /projects/gold-price/ (KRX gold market, won per gram and per 돈).

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::fx::{self, fmt_num};
use crate::util::today_kst;

pub type Series = Vec<(NaiveDate, f64)>;

/// Liters in one oil barrel (42 US gallons).
pub const LITERS_PER_BARREL: f64 = 158.987;

pub struct Index {
    pub slug: &'static str,
    pub name: &'static str,
    pub code: &'static str,
    pub market: &'static str,
    pub base: &'static str,
    pub metric: &'static str,
    pub value_metric: &'static str,
    pub cap_metric: &'static str,
}

pub static INDICES: &[Index] = &[
    Index {
        slug: "kospi",
        name: "코스피",
        code: "KOSPI",
        market: "유가증권시장",
        base: "1980년 1월 4일 = 100",
        metric: "mk_kospi",
        value_metric: "mk_kospi_value",
        cap_metric: "mk_kospi_cap",
    },
    Index {
        slug: "kosdaq",
        name: "코스닥",
        code: "KOSDAQ",
        market: "코스닥시장",
        base: "1996년 7월 1일 = 1,000",
        metric: "mk_kosdaq",
        value_metric: "mk_kosdaq_value",
        cap_metric: "mk_kosdaq_cap",
    },
];

pub fn index(slug: &str) -> Option<&'static Index> {
    INDICES.iter().find(|i| i.slug == slug)
}

impl Index {
    fn view(&self) -> Value {
        json!({
            "slug": self.slug, "name": self.name, "code": self.code, "market": self.market, "base": self.base,
            "url": crate::routes::reverse("stock_index_detail", &[self.slug.to_string()]).unwrap_or_default(),
        })
    }
}

/// Stored series by metric since a date, in one query.
pub async fn load_series(db: &PgPool, metrics: &[&str], since: NaiveDate) -> anyhow::Result<HashMap<String, Series>> {
    let rows: Vec<(String, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT metric, observed_on, value FROM projects_macroobservation
         WHERE metric = ANY($1) AND observed_on >= $2 ORDER BY metric, observed_on",
    )
    .bind(metrics)
    .bind(since)
    .fetch_all(db)
    .await?;
    let mut out: HashMap<String, Series> = metrics.iter().map(|m| (m.to_string(), Vec::new())).collect();
    for (metric, date, value) in rows {
        if let Ok(v) = value.to_string().parse::<f64>() {
            out.entry(metric).or_default().push((date, v));
        }
    }
    Ok(out)
}

/// Last time any of the metrics was fetched, in KST text.
async fn fetched_at(db: &PgPool, metrics: &[&str]) -> anyhow::Result<Option<String>> {
    let row: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_macroobservation WHERE metric = ANY($1) HAVING max(fetched_at) IS NOT NULL")
            .bind(metrics)
            .fetch_optional(db)
            .await?;
    Ok(row.map(|r| (r.0 + Duration::hours(9)).format("%Y-%m-%d %H:%M").to_string()))
}

/// 억원 amount as "12조 3,456억" / "3,456억".
pub fn eok(value: f64) -> String {
    let sign = if value < 0.0 { "-" } else { "" };
    let v = value.abs().round();
    let jo = (v / 10000.0).floor();
    let rest = v - jo * 10000.0;
    if jo >= 1.0 {
        if rest >= 1.0 { format!("{sign}{}조 {}억", fmt_num(jo, 0), fmt_num(rest, 0)) } else { format!("{sign}{}조", fmt_num(jo, 0)) }
    } else {
        format!("{sign}{}억", fmt_num(rest, 0))
    }
}

#[derive(Serialize)]
struct DayRow {
    date: String,
    close: String,
    change: Option<fx::Change>,
    value: Option<String>,
}

fn day_rows(series: &Series, value: &Series, days: usize) -> Vec<DayRow> {
    let value: HashMap<NaiveDate, f64> = value.iter().copied().collect();
    series
        .iter()
        .enumerate()
        .rev()
        .take(days)
        .map(|(i, (d, v))| DayRow {
            date: d.to_string(),
            close: fmt_num(*v, 2),
            change: (i > 0).then(|| fx::change_of(series[i - 1].1, *v)),
            value: value.get(d).map(|x| eok(*x)),
        })
        .collect()
}

fn index_card(ix: &Index, data: &HashMap<String, Series>) -> Option<Value> {
    let s = fx::summarize(data.get(ix.metric)?)?;
    // An amount of another day than the close is left out.
    let amount = |metric: &str| data.get(metric)?.last().filter(|p| p.0.to_string() == s.date).map(|p| eok(p.1));
    Some(json!({"index": ix.view(), "value": amount(ix.value_metric), "cap": amount(ix.cap_metric), "summary": s}))
}

fn all_metrics() -> Vec<&'static str> {
    INDICES.iter().flat_map(|i| [i.metric, i.value_metric, i.cap_metric]).collect()
}

/// KOSPI and KOSDAQ latest close with change and a 1-month sparkline, for
/// the finance dashboard and the home page.
pub async fn index_quotes(db: &PgPool) -> anyhow::Result<Vec<Value>> {
    let metrics: Vec<&str> = INDICES.iter().map(|i| i.metric).collect();
    let data = load_series(db, &metrics, today_kst() - Duration::days(45)).await?;
    Ok(INDICES
        .iter()
        .filter_map(|ix| {
            let s = fx::summarize(data.get(ix.metric)?)?;
            Some(json!({"index": ix.view(), "rate": s.rate, "date": s.date, "change": s.change, "sparkline": s.sparkline}))
        })
        .collect())
}

/// Months listed on the index page, and added up as "12개월".
const FLOW_MONTHS: usize = 12;

/// Million dollars as {text, dir} in 억 달러: "-188.5".
fn flow(million: f64) -> Value {
    let v = (million / 10.0).round() / 10.0;
    let dir = if v > 0.0 {
        "up"
    } else if v < 0.0 {
        "down"
    } else {
        "flat"
    };
    json!({"text": fx::signed(v, 1), "dir": dir})
}

/// Foreign money into Korean stocks and bonds by month, newest first (each
/// month both have), and per kind the last month, the one before, and the
/// sums of 3 and 12 months. None until collected.
fn flows(stocks: &Series, bonds: &Series, today: NaiveDate) -> Option<Value> {
    let bonds: HashMap<NaiveDate, f64> = bonds.iter().copied().collect();
    let months: Vec<(NaiveDate, [f64; 3])> =
        stocks.iter().rev().filter_map(|(d, s)| bonds.get(d).map(|b| (*d, [*s, *b, s + b]))).take(FLOW_MONTHS).collect();
    let latest = months.first()?.0;
    let sum = |kind: usize, n: usize| (months.len() >= n).then(|| flow(months[..n].iter().map(|m| m.1[kind]).sum()));
    let rows: Vec<Value> = ["주식", "채권", "합계"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            json!({"name": name, "last": flow(months[0].1[i]), "previous": months.get(1).map(|m| flow(m.1[i])), "sum3": sum(i, 3), "sum12": sum(i, 12)})
        })
        .collect();
    Some(json!({
        "month": crate::jobs::rates::month_label(latest),
        "late": crate::freshness::is_late("ff_stocks", latest, today),
        "rows": rows,
        "months": months.iter().map(|(d, v)| json!({"month": d.format("%Y-%m").to_string(), "values": v.map(flow)})).collect::<Vec<_>>(),
    }))
}

/// [`flows`] from the stored series (hub and index page).
pub async fn foreign_flows(db: &PgPool, today: NaiveDate) -> anyhow::Result<Option<Value>> {
    let data = load_series(db, &["ff_stocks", "ff_bonds"], today - Duration::days(600)).await?;
    Ok(flows(&data["ff_stocks"], &data["ff_bonds"], today))
}

pub async fn stock_index(app: &Shared, req: Req) -> HandlerResult {
    let metrics = all_metrics();
    let data = load_series(&app.db, &metrics, today_kst() - Duration::days(400)).await?;
    let cards: Vec<Value> = INDICES.iter().filter_map(|ix| index_card(ix, &data)).collect();
    let empty = Series::new();
    let get = |m: &str| data.get(m).unwrap_or(&empty);
    // Both indices side by side for the last 10 trading days.
    let kospi = day_rows(get("mk_kospi"), get("mk_kospi_value"), 10);
    let kosdaq: HashMap<String, DayRow> =
        day_rows(get("mk_kosdaq"), get("mk_kosdaq_value"), 15).into_iter().map(|r| (r.date.clone(), r)).collect();
    let days: Vec<Value> = kospi.into_iter().map(|k| json!({"date": k.date.clone(), "kosdaq": kosdaq.get(&k.date), "kospi": k})).collect();
    render(
        app,
        &req,
        "stock-index.html",
        json!({
            "cards": cards,
            "days": days,
            "foreign": foreign_flows(&app.db, today_kst()).await?,
            "fetched_at": fetched_at(&app.db, &metrics).await?,
            "has_key": !app.config.data_go_kr_api_key.is_empty(),
        }),
    )
    .await
}

pub async fn stock_index_detail(app: &Shared, req: Req) -> HandlerResult {
    let ix = index(req.route.param("index")).ok_or(AppError::NotFound)?;
    let metrics = [ix.metric, ix.value_metric, ix.cap_metric];
    let data = load_series(&app.db, &metrics, today_kst() - Duration::days(400)).await?;
    let card = index_card(ix, &data);
    let empty = Series::new();
    let get = |m: &str| data.get(m).unwrap_or(&empty);
    let recent = day_rows(get(ix.metric), get(ix.value_metric), 20);
    let others: Vec<Value> = INDICES.iter().filter(|o| o.slug != ix.slug).map(|o| o.view()).collect();
    render(
        app,
        &req,
        "stock-index-detail.html",
        json!({
            "index": ix.view(),
            "card": card,
            "recent": recent,
            "others": others,
            "fetched_at": fetched_at(&app.db, &metrics).await?,
            "has_key": !app.config.data_go_kr_api_key.is_empty(),
        }),
    )
    .await
}

pub struct Oil {
    pub key: &'static str,
    pub name: &'static str,
    pub metric: &'static str,
    pub about: &'static str,
}

pub static OILS: &[Oil] = &[
    Oil { key: "wti", name: "WTI", metric: "wti_oil", about: "미국 서부 텍사스산 원유, 뉴욕 기준 유가" },
    Oil { key: "brent", name: "브렌트유", metric: "brent_oil", about: "북해산 원유, 유럽·중동 원유 가격의 기준" },
];

/// Won per barrel and per liter for a dollar price.
pub fn won_prices(usd_per_barrel: f64, usd_krw: f64) -> (f64, f64) {
    let barrel = usd_per_barrel * usd_krw;
    (barrel, barrel / LITERS_PER_BARREL)
}

pub async fn oil_price(app: &Shared, req: Req) -> HandlerResult {
    let mut metrics: Vec<&str> = OILS.iter().map(|o| o.metric).collect();
    metrics.push("fx_usd");
    let data = load_series(&app.db, &metrics, today_kst() - Duration::days(400)).await?;
    let usd = data.get("fx_usd").and_then(|s| s.last().copied());
    let oils: Vec<Value> = OILS
        .iter()
        .filter_map(|o| {
            let s = fx::summarize(data.get(o.metric)?)?;
            let won = usd.map(|(d, rate)| {
                let (barrel, liter) = won_prices(s.value, rate);
                json!({"barrel": fmt_num(barrel, 0), "liter": fmt_num(liter, 1), "rate": fmt_num(rate, 2), "rate_date": d.to_string()})
            });
            Some(json!({"key": o.key, "name": o.name, "about": o.about, "summary": s, "won": won}))
        })
        .collect();
    // WTI and Brent side by side with the Brent - WTI spread.
    let empty = Series::new();
    let wti: HashMap<NaiveDate, f64> = data.get("wti_oil").unwrap_or(&empty).iter().copied().collect();
    let brent = data.get("brent_oil").unwrap_or(&empty);
    let mut dates: Vec<NaiveDate> = wti.keys().copied().chain(brent.iter().map(|p| p.0)).collect();
    dates.sort_unstable();
    dates.dedup();
    let brent_map: HashMap<NaiveDate, f64> = brent.iter().copied().collect();
    let days: Vec<Value> = dates
        .iter()
        .rev()
        .take(20)
        .map(|d| {
            let (w, b) = (wti.get(d), brent_map.get(d));
            json!({
                "date": d.to_string(),
                "wti": w.map(|v| fmt_num(*v, 2)),
                "brent": b.map(|v| fmt_num(*v, 2)),
                "spread": w.zip(b).map(|(w, b)| fmt_num(b - w, 2)),
            })
        })
        .collect();
    render(
        app,
        &req,
        "oil-price.html",
        json!({
            "oils": oils,
            "days": days,
            "fetched_at": fetched_at(&app.db, &["wti_oil", "brent_oil"]).await?,
            "has_key": !app.config.eia_api_key.is_empty(),
            "liters": LITERS_PER_BARREL,
        }),
    )
    .await
}

/// Grams in one 돈.
pub const GRAMS_PER_DON: f64 = 3.75;

/// Weights of the 금값 table: (label, weight shown beside it, grams).
const GOLD_WEIGHTS: &[(&str, &str, f64)] = &[
    ("1g", "", 1.0),
    ("반 돈", "1.875g", 1.875),
    ("한 돈", "3.75g", GRAMS_PER_DON),
    ("두 돈", "7.5g", 7.5),
    ("세 돈", "11.25g", 11.25),
    ("다섯 돈", "18.75g", 18.75),
    ("한 냥", "열 돈, 37.5g", 37.5),
    ("100g", "", 100.0),
    ("1kg", "", 1000.0),
];

/// Share of gold: (key, label, factor). 18K is 750, 14K is 585 per mille.
const GOLD_PURITIES: &[(&str, &str, f64)] = &[("24k", "순금 24K", 1.0), ("18k", "18K", 0.75), ("14k", "14K", 0.585)];

/// Won for `grams` of gold at `price` won per gram.
fn gold_won(price: f64, grams: f64, purity: f64) -> String {
    fmt_num(price * grams * purity, 0)
}

pub async fn gold_price(app: &Shared, req: Req) -> HandlerResult {
    let metrics = ["gk_close", "gk_high", "gk_low", "gk_volume"];
    let data = load_series(&app.db, &metrics, today_kst() - Duration::days(400)).await?;
    let on = |m: &str| -> HashMap<NaiveDate, f64> { data.get(m).map(|s| s.iter().copied().collect()).unwrap_or_default() };
    let (high, low, volume) = (on("gk_high"), on("gk_low"), on("gk_volume"));
    let close = data.get("gk_close").cloned().unwrap_or_default();
    let summary = fx::summarize_with(&close, 0);
    let gold = summary.as_ref().map(|s| {
        let weights: Vec<Value> = GOLD_WEIGHTS
            .iter()
            .map(|(label, sub, grams)| {
                let won: Vec<String> = GOLD_PURITIES.iter().map(|p| gold_won(s.value, *grams, p.2)).collect();
                json!({"label": label, "sub": sub, "won": won})
            })
            .collect();
        let don = fx::summarize_with(&close.iter().map(|(d, v)| (*d, v * GRAMS_PER_DON)).collect::<Series>(), 0);
        json!({"don": don.map(|d| json!({"rate": d.rate, "change": d.change, "high": d.high, "low": d.low})), "weights": weights})
    });
    let days: Vec<Value> = close
        .iter()
        .enumerate()
        .rev()
        .take(20)
        .map(|(i, (d, v))| {
            json!({
                "date": d.to_string(),
                "close": fmt_num(*v, 0),
                "change": (i > 0).then(|| fx::change_of(close[i - 1].1, *v)),
                "don": gold_won(*v, GRAMS_PER_DON, 1.0),
                "high": high.get(d).map(|v| fmt_num(*v, 0)),
                "low": low.get(d).map(|v| fmt_num(*v, 0)),
                "volume": volume.get(d).map(|v| fmt_num(v / 1000.0, 1)),
            })
        })
        .collect();
    render(
        app,
        &req,
        "gold-price.html",
        json!({
            "summary": summary,
            "gold": gold,
            "days": days,
            "purities": GOLD_PURITIES.iter().map(|(key, label, factor)| json!({"key": key, "label": label, "factor": factor})).collect::<Vec<_>>(),
            "fetched_at": fetched_at(&app.db, &["gk_close"]).await?,
            "has_key": !app.config.data_go_kr_api_key.is_empty(),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_gold_by_weight_and_purity() {
        // 195,540원/g on 2026-08-07 (the sample of the official guide).
        assert_eq!(gold_won(195_540.0, GRAMS_PER_DON, 1.0), "733,275");
        assert_eq!(gold_won(195_540.0, GRAMS_PER_DON, 0.75), "549,956");
        assert_eq!(gold_won(195_540.0, 1.0, 0.585), "114,391");
        assert!(GOLD_WEIGHTS.iter().any(|w| w.2 == GRAMS_PER_DON * 10.0));
    }

    #[test]
    fn adds_up_foreign_flows() {
        // Bank of Korea figures, February to October 2026.
        let month = |m: u32| NaiveDate::from_ymd_opt(2026, m, 1).unwrap();
        let series = |v: &[f64]| -> Series { v.iter().zip(2..).map(|(v, m)| (month(m), *v)).collect() };
        let stocks = series(&[-13267.6, -29326.9, -1241.9, -31051.2, -31612.3, 5982.0, -468.4, -13735.0, -18851.0]);
        let bonds = series(&[1331.5, -4715.9, 4754.0, 6399.9, 5288.2, 2191.4, -4379.3, -74.4, 1454.1]);
        let today = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let got = flows(&stocks, &bonds, today).unwrap();
        assert_eq!((&got["month"], &got["late"]), (&json!("2026년 10월"), &json!(false)));
        assert_eq!(got["rows"][0]["last"], json!({"text": "-188.5", "dir": "down"}));
        assert_eq!(got["rows"][1]["last"], json!({"text": "+14.5", "dir": "up"}));
        assert_eq!(got["rows"][2]["sum3"]["text"], "-360.5");
        assert_eq!(got["rows"][0]["sum12"], Value::Null, "nine months are not twelve");
        assert_eq!(got["months"].as_array().unwrap().len(), 9);
        // A month only one of them has is not added up.
        assert_eq!(flows(&stocks, &bonds[..8].to_vec(), today).unwrap()["month"], "2026년 9월");
        assert!(flows(&stocks, &Series::new(), today).is_none());
    }

    #[test]
    fn formats_eok_amounts() {
        assert_eq!(eok(123456.0), "12조 3,456억");
        assert_eq!(eok(120000.0), "12조");
        assert_eq!(eok(-3456.4), "-3,456억");
    }

    #[test]
    fn converts_oil_to_won() {
        let (barrel, liter) = won_prices(70.0, 1400.0);
        assert_eq!(barrel, 98000.0);
        assert!((liter - 616.4).abs() < 0.1);
    }
}
