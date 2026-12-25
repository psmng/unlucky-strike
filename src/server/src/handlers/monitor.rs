//! Figures for the finance hub (/projects/finance/), laid out as one dense
//! market screen: FX, stock indices, oil, Korean and US rates, spreads,
//! yield curves, bank rates and Seoul apartments. Reads only stored data
//! (`projects_macroobservation` and the product and real-estate tables);
//! the scheduler jobs fill them. /projects/finance/monitor/ (briefly a page
//! of its own) redirects to the hub.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{Value, json};

use crate::app::{HandlerResult, redirect};
use crate::freshness;
use crate::fx::{self, fmt_num};
use crate::handlers::markets::{self, LITERS_PER_BARREL, Series};
use crate::handlers::realestate::{eok, open_in_area};
use crate::jobs::apt_trade::month_start;

/// Days of history loaded: one year back plus room for "1년 전".
const HISTORY_DAYS: i64 = 400;
/// Days drawn in a row's sparkline.
const SPARK_DAYS: i64 = 90;

/// Value on `date` or the closest earlier observation.
pub fn on_or_before(series: &Series, date: NaiveDate) -> Option<f64> {
    series.iter().rev().find(|p| p.0 <= date).map(|p| p.1)
}

/// Observation before the latest one (the previous trading day).
fn previous(series: &Series) -> Option<f64> {
    series.len().checked_sub(2).map(|i| series[i].1)
}

fn dir(diff: f64, eps: f64) -> &'static str {
    if diff > eps {
        "up"
    } else if diff < -eps {
        "down"
    } else {
        "flat"
    }
}

/// Percent change as {text, dir}: "+1.23%".
pub fn pct_change(from: Option<f64>, to: f64) -> Value {
    match from {
        Some(f) if f != 0.0 => {
            let p = (to - f) / f * 100.0;
            let p = (p * 100.0).round() / 100.0;
            let sign = if p > 0.0 { "+" } else { "" };
            json!({"text": format!("{sign}{}%", fmt_num(p, 2)), "dir": dir(p, 0.0)})
        }
        _ => Value::Null,
    }
}

/// Change of a rate in basis points as {text, dir}: "+12bp".
pub fn bp_change(from: Option<f64>, to: f64) -> Value {
    match from {
        Some(f) => {
            let bp = ((to - f) * 100.0).round();
            let sign = if bp > 0.0 { "+" } else { "" };
            json!({"text": format!("{sign}{}", fmt_num(bp, 0)), "dir": dir(bp, 0.0)})
        }
        None => Value::Null,
    }
}

/// Sparkline points (100 x 24 box) for the last `days` days.
fn spark(series: &Series, end: NaiveDate, days: i64) -> String {
    let values: Vec<f64> = series.iter().filter(|p| p.0 > end - Duration::days(days)).map(|p| p.1).collect();
    if values.len() < 2 { String::new() } else { fx::polyline(&values, 100.0, 24.0) }
}

/// Where the latest value sits in the 52-week range, 0..100.
fn range_52w(series: &Series, end: NaiveDate, decimals: usize) -> Value {
    let year: Vec<f64> = series.iter().filter(|p| p.0 > end - Duration::days(365)).map(|p| p.1).collect();
    let (Some(last), true) = (year.last(), year.len() > 1) else { return Value::Null };
    let (lo, hi) = year.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let pos = if hi > lo { (last - lo) / (hi - lo) * 100.0 } else { 50.0 };
    // Whole numbers for large levels keep the column narrow.
    let decimals = if hi >= 100.0 { 0 } else { decimals };
    json!({"low": fmt_num(lo, decimals), "high": fmt_num(hi, decimals), "pos": format!("{pos:.0}")})
}

/// A price-like row (FX, index, oil): level with percent changes.
fn quote_row(name: &str, sub: &str, url: &str, series: &Series, decimals: usize) -> Value {
    let Some(&(date, last)) = series.last() else {
        return json!({"name": name, "sub": sub, "url": url, "value": null});
    };
    json!({
        "name": name, "sub": sub, "url": url,
        "value": fmt_num(last, decimals),
        "date": date.format("%m-%d").to_string(),
        "d1": pct_change(previous(series), last),
        "m1": pct_change(on_or_before(series, date - Duration::days(30)), last),
        "y1": pct_change(on_or_before(series, date - Duration::days(365)), last),
        "range": range_52w(series, date, decimals),
        "spark": spark(series, date, SPARK_DAYS),
        "dir": dir(last - previous(series).unwrap_or(last), 0.0),
    })
}

/// Large balances (억원) in 조 with two decimals, small ones in 억.
fn jo(value: f64) -> String {
    if value.abs() >= 10000.0 { format!("{}조", fmt_num(value / 10000.0, 2)) } else { markets::eok(value) }
}

/// [`range_52w`] in the unit [`jo`] shows, so the bar's ends read "78.20 / 91.05".
fn fund_range(series: &Series, end: NaiveDate) -> Value {
    let unit = if series.last().is_some_and(|p| p.1 >= 10000.0) { 10000.0 } else { 1.0 };
    range_52w(&series.iter().map(|(d, v)| (*d, v / unit)).collect(), end, 2)
}

/// A 증시 자금 row: balance in 억원 with percent changes.
fn fund_row(name: &str, series: &Series) -> Value {
    let Some(&(date, last)) = series.last() else { return json!({"name": name, "value": null}) };
    json!({
        "name": name,
        "value": jo(last),
        "date": date.format("%m-%d").to_string(),
        "d1": pct_change(previous(series), last),
        "m1": pct_change(on_or_before(series, date - Duration::days(30)), last),
        "y1": pct_change(on_or_before(series, date - Duration::days(365)), last),
        "range": fund_range(series, date),
        "spark": spark(series, date, SPARK_DAYS),
        "dir": dir(last - previous(series).unwrap_or(last), 0.0),
    })
}

/// 신용거래융자 as a share of 투자자예탁금 on the last day both have, and on
/// the closest day a year before.
fn margin_ratio(deposits: &Series, loans: &Series) -> Option<Value> {
    let both: Series = loans
        .iter()
        .filter_map(|(d, loan)| {
            let i = deposits.binary_search_by_key(d, |p| p.0).ok()?;
            (deposits[i].1 > 0.0).then(|| (*d, loan / deposits[i].1 * 100.0))
        })
        .collect();
    let &(date, last) = both.last()?;
    Some(json!({
        "value": fmt_num(last, 1),
        "date": date.format("%m-%d").to_string(),
        "year_ago": on_or_before(&both, date - Duration::days(365)).map(|v| fmt_num(v, 1)),
    }))
}

/// A rate row: level in % with changes in basis points.
fn rate_row(name: &str, url: &str, series: &Series) -> Value {
    let Some(&(date, last)) = series.last() else {
        return json!({"name": name, "url": url, "value": null});
    };
    json!({
        "name": name, "url": url,
        "value": fmt_num(last, 2),
        "date": date.format("%m-%d").to_string(),
        "d1": bp_change(previous(series), last),
        "m1": bp_change(on_or_before(series, date - Duration::days(30)), last),
        "y1": bp_change(on_or_before(series, date - Duration::days(365)), last),
        "spark": spark(series, date, 365),
        "dir": dir(last - previous(series).unwrap_or(last), 0.0),
        "negative": last < 0.0,
    })
}

/// A monthly rate row (bank rates): change from the previous month and a year before.
fn monthly_row(name: &str, url: &str, series: &Series) -> Value {
    let Some(&(date, last)) = series.last() else {
        return json!({"name": name, "url": url, "value": null});
    };
    json!({
        "name": name, "url": url,
        "value": fmt_num(last, 2),
        "date": date.format("%Y-%m").to_string(),
        "d1": bp_change(previous(series), last),
        "y1": bp_change(on_or_before(series, date - Duration::days(360)), last),
    })
}

/// a - b on a's dates, with b carried forward (series published on different days).
pub fn spread_carried(a: &Series, b: &Series) -> Series {
    a.iter().filter_map(|(d, v)| on_or_before(b, *d).map(|w| (*d, ((v - w) * 10000.0).round() / 10000.0))).collect()
}

/// Two yield curves on one log-maturity axis in a 300 x 120 box.
pub fn curves(sets: &[(&str, Vec<(f64, f64)>)]) -> Option<Value> {
    let points: Vec<&(f64, f64)> = sets.iter().flat_map(|s| s.1.iter()).collect();
    if points.is_empty() {
        return None;
    }
    let lo = points.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let hi = points.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let (lo, hi) = ((lo * 4.0).floor() / 4.0, (hi * 4.0).ceil() / 4.0);
    let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 0.25, hi + 0.25) };
    let x = |years: f64| (years * 4.0).ln() / 120f64.ln() * 280.0 + 10.0;
    let y = |v: f64| 110.0 - (v - lo) / (hi - lo) * 100.0;
    let lines: Vec<Value> = sets
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.1.is_empty())
        .map(|(i, (name, pts))| {
            json!({
                "name": name, "class": format!("mm-c{i}"),
                "points": pts.iter().map(|(m, v)| format!("{:.1},{:.1}", x(*m), y(*v))).collect::<Vec<_>>().join(" "),
                "dots": pts.iter().map(|(m, v)| json!({"x": format!("{:.1}", x(*m)), "y": format!("{:.1}", y(*v))})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let ticks: Vec<Value> = [(0.25, "3M"), (1.0, "1Y"), (2.0, "2Y"), (5.0, "5Y"), (10.0, "10Y"), (30.0, "30Y")]
        .iter()
        .map(|(m, l)| json!({"x": format!("{:.1}", x(*m)), "label": l}))
        .collect();
    Some(json!({"lines": lines, "ticks": ticks, "high": fmt_num(hi, 2), "low": fmt_num(lo, 2)}))
}

/// Mark a row whose source has published nothing new for longer than it
/// normally takes, so the page can say so next to the old value.
fn mark_late(mut row: Value, late: bool) -> Value {
    if late {
        row["late"] = json!(true);
    }
    row
}

const KR_RATES: &[(&str, &str)] = &[
    ("ir_base", "기준금리"),
    ("ir_call", "콜금리 1일"),
    ("ir_cd91", "CD 91일"),
    ("ir_ktb1", "국고채 1년"),
    ("ir_ktb3", "국고채 3년"),
    ("ir_ktb5", "국고채 5년"),
    ("ir_ktb10", "국고채 10년"),
    ("ir_ktb30", "국고채 30년"),
    ("ir_corp_aa", "회사채 AA- 3년"),
    ("ir_corp_bbb", "회사채 BBB- 3년"),
];
const US_RATES: &[(&str, &str)] = &[
    ("us_fed_upper", "기준금리 상단"),
    ("us_effr", "실효 연방기금"),
    ("us_t3m", "국채 3개월"),
    ("us_t2y", "국채 2년"),
    ("us_t5y", "국채 5년"),
    ("us_t10y", "국채 10년"),
    ("us_t30y", "국채 30년"),
];
const BANK_RATES: &[(&str, &str)] =
    &[("ir_deposit", "정기예금"), ("ir_mortgage", "주택담보대출"), ("ir_credit", "일반신용대출"), ("ir_household", "가계대출")];
/// 증시 자금 balances (jobs/market_funds.rs, 억원).
const FUNDS: &[(&str, &str)] = &[
    ("mf_deposit", "투자자예탁금"),
    ("mf_margin_loan", "신용거래융자"),
    ("mf_securities_loan", "예탁증권담보융자"),
    ("mf_stock_loan", "신용거래대주"),
];
const FX_CODES: &[&str] = &["usd", "jpy", "eur", "cny", "gbp", "aud", "hkd"];
const KR_CURVE: &[(&str, f64)] =
    &[("ir_ktb1", 1.0), ("ir_ktb2", 2.0), ("ir_ktb3", 3.0), ("ir_ktb5", 5.0), ("ir_ktb10", 10.0), ("ir_ktb20", 20.0), ("ir_ktb30", 30.0)];
const US_CURVE: &[(&str, f64)] =
    &[("us_t3m", 0.25), ("us_t1y", 1.0), ("us_t2y", 2.0), ("us_t5y", 5.0), ("us_t10y", 10.0), ("us_t30y", 30.0)];

fn url(name: &str, args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    crate::routes::reverse(name, &args).unwrap_or_default()
}

fn kst_text(t: &DateTime<Utc>) -> String {
    t.with_timezone(&*crate::util::KST).format("%m-%d %H:%M").to_string()
}

/// Seoul is 시군구 codes 11xxx. They are matched with BETWEEN, not
/// `LIKE '11%'`: under the database's en_US collation LIKE cannot use the
/// (region_code, deal_date) index, so it read the whole country's month.
async fn seoul_trades(db: &sqlx::PgPool, today: NaiveDate) -> anyhow::Result<Value> {
    let month = month_start(today, 1);
    let next = month_start(today, 0);
    let stats: Option<(i64, Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT count(*), percentile_cont(0.5) WITHIN GROUP (ORDER BY price),
                percentile_cont(0.5) WITHIN GROUP (ORDER BY price / (area / 3.3058))::float8
         FROM projects_apttrade WHERE region_code BETWEEN '11000' AND '11999' AND deal_date >= $1 AND deal_date < $2 AND NOT cancelled AND area > 0
         HAVING count(*) > 0",
    )
    .bind(month)
    .bind(next)
    .fetch_optional(db)
    .await?;
    // Deals are filed up to 30 days after the contract, so last month still
    // grows. The year-on-year volume compares the month before it, which is
    // fully filed, with the same month a year earlier.
    let closed_month = month_start(today, 2);
    let volumes: Vec<(NaiveDate, i64)> = sqlx::query_as(
        "SELECT deal_month, sum(trades)::int8 FROM projects_apttrade_month
         WHERE region_code BETWEEN '11000' AND '11999' AND deal_month IN ($1, $2) GROUP BY 1",
    )
    .bind(closed_month)
    .bind(month_start(today, 14))
    .fetch_all(db)
    .await?;
    let volume = |month: NaiveDate| volumes.iter().find(|v| v.0 == month && v.1 > 0).map(|v| v.1 as f64);
    let closed = volume(closed_month).map(|n| {
        json!({
            "month": closed_month.format("%Y-%m").to_string(),
            "count": fmt_num(n, 0),
            "yoy": pct_change(volume(month_start(today, 14)), n),
        })
    });
    let districts: Vec<(String, String, i32, Option<i32>)> = sqlx::query_as(
        "SELECT m.region_code, r.name, m.trades, m.median_price FROM projects_apttrade_month m
         JOIN projects_region r ON r.code = m.region_code
         WHERE m.region_code BETWEEN '11000' AND '11999' AND m.deal_month = $1 AND m.trades > 0
         ORDER BY m.median_price DESC NULLS LAST LIMIT 5",
    )
    .bind(month)
    .fetch_all(db)
    .await?;
    let rent: Option<(i64, Option<f64>)> = sqlx::query_as(
        "SELECT count(*), percentile_cont(0.5) WITHIN GROUP (ORDER BY deposit)::float8
         FROM projects_aptrent WHERE region_code BETWEEN '11000' AND '11999' AND deal_date >= $1 AND deal_date < $2 AND monthly_rent = 0
         HAVING count(*) > 0",
    )
    .bind(month)
    .bind(next)
    .fetch_optional(db)
    .await?;
    let ratio: Option<(f64,)> = sqlx::query_as(
        "SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY jeonse_ratio)::float8 FROM projects_region
         WHERE code BETWEEN '11000' AND '11999' AND active AND jeonse_ratio IS NOT NULL HAVING count(*) > 0",
    )
    .fetch_optional(db)
    .await?;
    let Some((count, median, per_pyeong)) = stats else { return Ok(Value::Null) };
    Ok(json!({
        "jeonse": rent.as_ref().map(|r| fmt_num(r.0 as f64, 0)),
        "median_jeonse": rent.and_then(|r| r.1).map(|m| eok(m.round() as i64)),
        "jeonse_ratio": ratio.map(|r| fmt_num(r.0, 1)),
        "month": format!("{}", month.format("%Y-%m")),
        "count": fmt_num(count as f64, 0),
        "closed": closed,
        "median": median.map(|m| eok(m.round() as i64)),
        "per_pyeong": per_pyeong.map(|p| eok(p.round() as i64)),
        "districts": districts.iter().map(|(code, name, trades, median)| json!({
            "url": url("apt_trade_region", &[code]), "name": name, "trades": trades, "median": median.map(|m| eok(m as i64)),
        })).collect::<Vec<_>>(),
        "url": url("apt_trade", &[]),
    }))
}

/// Best 12-month bank deposit/savings base rate (the order of the comparison pages) and lowest apartment mortgage rate (FSS).
pub async fn best_products(db: &sqlx::PgPool) -> anyhow::Result<Vec<Value>> {
    let mut out = Vec::new();
    for (kind, label, route) in [("deposit", "정기예금 12개월 기본", "deposit_rates"), ("saving", "적금 12개월 기본", "savings_rates")]
    {
        let row: Option<(String, String, f64)> = sqlx::query_as(
            "SELECT p.company, p.name, (o->>'intr_rate')::float8 AS r FROM projects_finproduct p, jsonb_array_elements(p.options) o
             WHERE p.kind = $1 AND p.group_code = '020000' AND o->>'save_trm' = '12' AND jsonb_typeof(o->'intr_rate') = 'number'
             ORDER BY r DESC, (o->>'intr_rate2')::float8 DESC NULLS LAST, p.company, p.name LIMIT 1",
        )
        .bind(kind)
        .fetch_optional(db)
        .await?;
        if let Some((company, name, rate)) = row {
            out.push(json!({"label": label, "value": fmt_num(rate, 2), "who": format!("{company} {name}"), "url": url(route, &[])}));
        }
    }
    let row: Option<(String, String, f64)> = sqlx::query_as(
        "SELECT p.company, p.name, (o->>'lend_rate_min')::float8 AS r FROM projects_finproduct p, jsonb_array_elements(p.options) o
         WHERE p.kind = 'mortgage' AND p.group_code = '020000' AND o->>'mrtg_type_nm' = '아파트'
           AND jsonb_typeof(o->'lend_rate_min') = 'number'
         ORDER BY r, p.company LIMIT 1",
    )
    .fetch_optional(db)
    .await?;
    if let Some((company, name, rate)) = row {
        out.push(json!({"label": "주담대(아파트) 최저", "value": fmt_num(rate, 2), "who": format!("{company} {name}"), "url": url("mortgage_rates", &[])}));
    }
    Ok(out)
}

/// /projects/finance/monitor/ -> the hub, which now shows this screen.
pub fn moved() -> HandlerResult {
    Ok(redirect(&url("finance_dashboard", &[]), true))
}

/// Tiles of the headline strip: (metric, label, kind, route, route arg).
const HEADLINE: &[(&str, &str, &str, &str, Option<&str>)] = &[
    ("fx_usd", "원/달러", "price", "exchange_rate_currency", Some("usd")),
    ("fx_jpy", "원/100엔", "price", "exchange_rate_currency", Some("jpy")),
    ("mk_kospi", "코스피", "price", "stock_index_detail", Some("kospi")),
    ("mk_kosdaq", "코스닥", "price", "stock_index_detail", Some("kosdaq")),
    ("ir_base", "한국 기준금리", "rate", "interest_rates", None),
    ("ir_ktb3", "국고채 3년", "rate", "interest_rates", None),
    ("us_t10y", "미국채 10년", "rate", "us_interest_rates", None),
    ("wti_oil", "WTI", "price", "oil_price", None),
];

/// Metrics the headline strip reads.
pub fn headline_metrics() -> Vec<&'static str> {
    HEADLINE.iter().map(|h| h.0).collect()
}

/// The headline strip (hub and home): latest value, change from the
/// previous observation and a sparkline of the last [`SPARK_DAYS`] days.
/// `data` must hold every metric of [`headline_metrics`].
pub fn headline_rows(data: &HashMap<String, Series>, today: NaiveDate) -> Vec<Value> {
    let empty = Series::new();
    HEADLINE
        .iter()
        .map(|(m, label, kind, route, arg)| {
            let link = url(route, arg.as_slice());
            let s = data.get(*m).unwrap_or(&empty);
            match s.last() {
                None => json!({"label": label, "url": link, "value": null}),
                Some(&(date, last)) => {
                    let (value, change) = if *kind == "rate" {
                        (format!("{}%", fmt_num(last, 2)), bp_change(previous(s), last))
                    } else {
                        (fmt_num(last, 2), pct_change(previous(s), last))
                    };
                    let row = json!({"label": label, "url": link, "value": value, "change": change, "kind": kind,
                           "date": date.format("%m-%d").to_string(), "spark": spark(s, date, SPARK_DAYS),
                           "dir": dir(last - previous(s).unwrap_or(last), 0.0)});
                    mark_late(row, freshness::is_late(m, date, today))
                }
            }
        })
        .collect()
}

/// Template values for the market screen on the hub.
pub async fn context(db: &sqlx::PgPool, today: NaiveDate) -> anyhow::Result<serde_json::Map<String, Value>> {
    let mut metrics: Vec<String> = FX_CODES.iter().map(|c| format!("fx_{c}")).collect();
    for m in [
        "mk_kospi",
        "mk_kosdaq",
        "mk_kospi_foreign",
        "mk_kosdaq_foreign",
        "mk_kospi_value",
        "mk_kosdaq_value",
        "wti_oil",
        "brent_oil",
        "gk_close",
    ] {
        metrics.push(m.into());
    }
    for (m, _) in KR_RATES.iter().chain(US_RATES).chain(BANK_RATES) {
        metrics.push(m.to_string());
    }
    for (m, _) in KR_CURVE.iter().chain(US_CURVE) {
        if !metrics.iter().any(|x| x == m) {
            metrics.push(m.to_string());
        }
    }
    metrics.extend(FUNDS.iter().map(|(m, _)| m.to_string()));
    let refs: Vec<&str> = metrics.iter().map(String::as_str).collect();
    let data: HashMap<String, Series> = markets::load_series(db, &refs, today - Duration::days(HISTORY_DAYS)).await?;
    let get = |m: &str| -> &Series { &data[m] };
    let late = |m: &str| get(m).last().is_some_and(|p| freshness::is_late(m, p.0, today));

    // FX
    let fx_rows: Vec<Value> = FX_CODES
        .iter()
        .filter_map(|code| fx::currency(code))
        .map(|c| {
            let metric = c.metric();
            let link = url("exchange_rate_currency", &[c.slug]);
            mark_late(quote_row(&format!("{}/KRW", c.code), &c.unit_label(), &link, get(&metric), 2), late(&metric))
        })
        .collect();

    // Stocks and oil
    let mut equity_rows = Vec::new();
    for ix in markets::INDICES {
        let row = quote_row(ix.name, ix.code, &url("stock_index_detail", &[ix.slug]), get(ix.metric), 2);
        equity_rows.push(mark_late(row, late(ix.metric)));
    }
    let flows: Vec<Value> = markets::INDICES
        .iter()
        .map(|ix| {
            let foreign = get(ix.foreign_metric);
            let value = get(ix.value_metric);
            let five: f64 = foreign.iter().rev().take(5).map(|p| p.1).sum();
            let row = json!({
                "name": ix.name,
                "foreign": foreign.last().map(|p| json!({"text": signed_eok(p.1), "dir": dir(p.1, 0.5)})),
                "foreign5": (!foreign.is_empty()).then(|| json!({"text": signed_eok(five), "dir": dir(five, 0.5)})),
                "value": value.last().map(|p| markets::eok(p.1)),
                "date": foreign.last().map(|p| p.0).min(value.last().map(|p| p.0)).map(|d| d.format("%m-%d").to_string()),
            });
            mark_late(row, late(ix.foreign_metric) || late(ix.value_metric))
        })
        .collect();
    let usd = get("fx_usd").last().map(|p| p.1);
    let oil_rows: Vec<Value> = [("wti_oil", "WTI"), ("brent_oil", "Brent")]
        .iter()
        .map(|(m, name)| {
            let mut row = quote_row(name, "$/bbl", &url("oil_price", &[]), get(m), 2);
            if let (Some(p), Some(u)) = (get(m).last(), usd) {
                row["won_per_liter"] = json!(fmt_num(p.1 * u / LITERS_PER_BARREL, 0));
            }
            mark_late(row, late(m))
        })
        .collect();

    // Hidden until prices are collected (the API needs its own application).
    let gold = get("gk_close");
    let gold_rows: Vec<Value> = if gold.is_empty() {
        Vec::new()
    } else {
        vec![mark_late(quote_row("금 1g", "원", &url("gold_price", &[]), gold, 0), late("gk_close"))]
    };

    // Rates
    let rates = |set: &[(&str, &str)], link: &str, row: fn(&str, &str, &Series) -> Value| -> Vec<Value> {
        set.iter().map(|(m, name)| mark_late(row(name, link, get(m)), late(m))).collect()
    };
    let kr_rows = rates(KR_RATES, &url("interest_rates", &[]), rate_row);
    let us_rows = rates(US_RATES, &url("us_interest_rates", &[]), rate_row);
    let bank_rows = rates(BANK_RATES, &url("interest_rates", &[]), monthly_row);
    let spread_rows: Vec<Value> = [
        ("한미 기준금리 차", "ir_base", "us_fed_upper"),
        ("한미 10년물 차", "ir_ktb10", "us_t10y"),
        ("한국 10년-3년", "ir_ktb10", "ir_ktb3"),
        ("미국 10년-2년", "us_t10y", "us_t2y"),
        ("미국 10년-3개월", "us_t10y", "us_t3m"),
        ("신용 스프레드 AA-", "ir_corp_aa", "ir_ktb3"),
    ]
    .iter()
    .map(|(name, a, b)| {
        let mut row = rate_row(name, &url("interest_rates", &[]), &spread_carried(get(a), get(b)));
        // The date to show is the older side's: that is the one that is late.
        if let (Some(x), Some(y), true) = (get(a).last(), get(b).last(), row["date"].is_string()) {
            row["date"] = json!(x.0.min(y.0).format("%m-%d").to_string());
        }
        mark_late(row, late(a) || late(b))
    })
    .collect();
    let curve_now = |set: &[(&str, f64)]| -> Vec<(f64, f64)> { set.iter().filter_map(|(m, y)| get(m).last().map(|p| (*y, p.1))).collect() };
    let curve_then = |set: &[(&str, f64)]| -> Vec<(f64, f64)> {
        set.iter()
            .filter_map(|(m, y)| {
                let s = get(m);
                let last = s.last()?.0;
                on_or_before(s, last - Duration::days(365)).map(|v| (*y, v))
            })
            .collect()
    };
    let curve = curves(&[
        ("한국 국고채", curve_now(KR_CURVE)),
        ("미국 국채", curve_now(US_CURVE)),
        ("한국 1년 전", curve_then(KR_CURVE)),
        ("미국 1년 전", curve_then(US_CURVE)),
    ]);

    let fund_rows: Vec<Value> = FUNDS.iter().map(|(m, name)| mark_late(fund_row(name, get(m)), late(m))).collect();
    let fund_ratio = margin_ratio(get("mf_deposit"), get("mf_margin_loan"));

    let headline = headline_rows(&data, today);

    let fetched: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_macroobservation WHERE metric = ANY($1) HAVING max(fetched_at) IS NOT NULL")
            .bind(&metrics)
            .fetch_optional(db)
            .await?;
    let seoul_subs = open_in_area(db, "서울", 6).await?;
    let weekly = crate::handlers::priceindex::overview(db, 0).await?;
    let weekly_rows: Vec<Value> = weekly["summary"]
        .as_array()
        .map(|rows| rows.iter().filter(|r| matches!(r["name"].as_str(), Some("전국" | "수도권" | "서울"))).cloned().collect())
        .unwrap_or_default();
    let has_data = fetched.is_some();
    let (fin_events, fin_results) = crate::handlers::econcalendar::hub(db, today, 4, 3).await?;
    let Value::Object(map) = json!({
            "headline": headline,
            "fx_rows": fx_rows,
            "equity_rows": equity_rows,
            "flows": flows,
            "fund_rows": fund_rows,
            "fund_ratio": fund_ratio,
            "oil_rows": oil_rows,
        "gold_rows": gold_rows,
            "kr_rows": kr_rows,
            "us_rows": us_rows,
            "spread_rows": spread_rows,
            "bank_rows": bank_rows,
            "curve": curve,
            "products": best_products(db).await?,
            "seoul": seoul_trades(db, today).await?,
            "seoul_subs": seoul_subs,
            "weekly_week": weekly["week"].clone(),
            "weekly_rows": weekly_rows,
            "us_macro": crate::handlers::useconomy::compact(db, today).await?,
            "fin_events": fin_events,
            "fin_results": fin_results,
            "fetched_at": fetched.map(|(t,)| kst_text(&t)),
            "has_data": has_data,
    }) else {
        unreachable!("json! object")
    };
    Ok(map)
}

/// "+1,234억" / "-567억" for net purchases (억원).
fn signed_eok(value: f64) -> String {
    let text = markets::eok(value);
    if value > 0.5 { format!("+{text}") } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn changes() {
        assert_eq!(pct_change(Some(1400.0), 1414.0), json!({"text": "+1.00%", "dir": "up"}));
        assert_eq!(pct_change(Some(100.0), 99.5), json!({"text": "-0.50%", "dir": "down"}));
        assert_eq!(pct_change(None, 1.0), Value::Null);
        assert_eq!(bp_change(Some(2.50), 2.75), json!({"text": "+25", "dir": "up"}));
        assert_eq!(bp_change(Some(4.10), 4.03), json!({"text": "-7", "dir": "down"}));
        assert_eq!(bp_change(Some(3.0), 3.0), json!({"text": "0", "dir": "flat"}));
    }

    #[test]
    fn spreads_carry_the_slower_series() {
        let kr: Series = vec![(d("2026-12-01"), 2.5), (d("2026-12-02"), 2.5)];
        let us: Series = vec![(d("2026-11-30"), 3.75)];
        assert_eq!(spread_carried(&kr, &us), vec![(d("2026-12-01"), -1.25), (d("2026-12-02"), -1.25)]);
        assert!(spread_carried(&us, &kr).is_empty(), "no earlier Korean value");
    }

    #[test]
    fn rows_and_ranges() {
        let s: Series = vec![(d("2025-12-01"), 1300.0), (d("2026-11-09"), 1380.0), (d("2026-12-08"), 1400.0), (d("2026-12-09"), 1390.0)];
        let row = quote_row("USD/KRW", "1USD", "/x/", &s, 2);
        assert_eq!(row["value"], "1,390.00");
        assert_eq!(row["d1"]["dir"], "down");
        assert_eq!(row["m1"]["text"], "+0.72%");
        assert_eq!(row["y1"]["text"], "+6.92%");
        assert_eq!(row["range"]["pos"], "50", "1,380 ~ 1,400 within the year");
        let empty = rate_row("x", "/x/", &Vec::new());
        assert!(empty["value"].is_null());
    }

    #[test]
    fn headline_marks_late_values() {
        let data: HashMap<String, Series> =
            [("fx_usd".to_string(), vec![(d("2027-03-08"), 1400.0)]), ("mk_kospi".to_string(), vec![(d("2027-02-22"), 2500.0)])].into();
        let rows = headline_rows(&data, d("2027-03-09"));
        let row = |label: &str| rows.iter().find(|r| r["label"] == label).unwrap();
        assert!(row("원/달러")["late"].is_null());
        assert_eq!(
            (row("코스피")["late"].as_bool(), row("코스피")["value"].as_str()),
            (Some(true), Some("2,500.00")),
            "the old value stays"
        );
        assert!(row("WTI")["value"].is_null() && row("WTI")["late"].is_null(), "never collected is not late");
    }

    #[test]
    fn market_funds() {
        let deposits: Series = vec![(d("2025-12-17"), 500000.0), (d("2026-12-17"), 800000.0), (d("2026-12-18"), 850000.0)];
        let loans: Series = vec![(d("2025-12-17"), 200000.0), (d("2026-12-17"), 240000.0)];
        let row = fund_row("투자자예탁금", &deposits);
        assert_eq!((row["value"].as_str(), row["d1"]["text"].as_str()), (Some("85.00조"), Some("+6.25%")));
        assert_eq!((row["range"]["low"].as_str(), row["range"]["high"].as_str()), (Some("80.00"), Some("85.00")), "in 조, within a year");
        assert_eq!(fund_row("신용거래대주", &vec![(d("2026-12-18"), 50.12)])["value"], "50억");
        assert!(fund_row("x", &Vec::new())["value"].is_null());
        let ratio = margin_ratio(&deposits, &loans).unwrap();
        assert_eq!(ratio, json!({"value": "30.0", "date": "12-17", "year_ago": "40.0"}), "the last day both have");
        assert!(margin_ratio(&deposits, &Vec::new()).is_none());
    }

    #[test]
    fn curves_share_one_scale() {
        let c = curves(&[("a", vec![(0.25, 3.7), (30.0, 4.7)]), ("b", vec![])]).unwrap();
        assert_eq!(c["lines"].as_array().unwrap().len(), 1);
        assert_eq!(c["lines"][0]["points"], "10.0,94.0 290.0,14.0");
        assert_eq!((c["low"].as_str(), c["high"].as_str()), (Some("3.50"), Some("4.75")));
        assert!(curves(&[("a", vec![])]).is_none());
    }
}
