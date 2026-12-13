//! 배당 ETF pages: the list (/projects/etf/), one page per ETF
//! (/projects/etf/<ticker>/) and the finance hub panel. Distributions are
//! entered in the admin (projects_etf, projects_dividend): there is no free
//! source we may use commercially for ETF distributions or prices, so there
//! is no yield on price, only per-share amounts, their frequency and sums,
//! and won amounts at the latest stored exchange rate (projects_macroobservation).

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::fx::{self, fmt_num};
use crate::util::today_kst;

/// One stored distribution, amount per share in `currency`.
#[derive(Clone, Debug)]
pub struct Payment {
    pub record: Option<NaiveDate>,
    pub paid: NaiveDate,
    pub amount: f64,
    pub currency: String,
}

pub struct Etf {
    pub name: String,
    pub ticker: String,
    pub description: String,
    /// Oldest first.
    pub payments: Vec<Payment>,
}

impl Etf {
    /// Currency of the latest payment (an ETF pays in one currency).
    pub fn currency(&self) -> &str {
        self.payments.last().map(|p| p.currency.as_str()).unwrap_or("USD")
    }
}

/// Every ETF with its distributions (both tables are small).
pub async fn load(db: &PgPool) -> anyhow::Result<Vec<Etf>> {
    let etfs: Vec<(i32, String, String, String)> =
        sqlx::query_as("SELECT id, name, ticker, description FROM projects_etf ORDER BY id").fetch_all(db).await?;
    let rows: Vec<(i32, Option<NaiveDate>, NaiveDate, Decimal, String)> = sqlx::query_as(
        "SELECT d.etf_id, d.record_date, d.paid_date, d.amount, c.code FROM projects_dividend d
         JOIN projects_currency c ON c.id = d.currency_id ORDER BY d.paid_date, d.id",
    )
    .fetch_all(db)
    .await?;
    Ok(etfs
        .into_iter()
        .map(|(id, name, ticker, description)| Etf {
            name,
            ticker,
            description,
            payments: rows
                .iter()
                .filter(|r| r.0 == id)
                .map(|r| Payment {
                    record: r.1,
                    paid: r.2,
                    amount: r.3.to_string().parse().unwrap_or(0.0),
                    currency: r.4.trim().to_uppercase(),
                })
                .collect(),
        })
        .collect())
}

/// Latest stored won rate for one unit of `code` and its date (None for KRW
/// or a currency the site does not collect).
pub async fn won_rate(db: &PgPool, code: &str) -> anyhow::Result<Option<(f64, NaiveDate)>> {
    let Some(cur) = fx::CURRENCIES.iter().find(|c| c.code == code) else {
        return Ok(None);
    };
    let row: Option<(Decimal, NaiveDate)> =
        sqlx::query_as("SELECT value, observed_on FROM projects_macroobservation WHERE metric = $1 ORDER BY observed_on DESC LIMIT 1")
            .bind(cur.metric())
            .fetch_optional(db)
            .await?;
    Ok(row.and_then(|(v, d)| v.to_string().parse::<f64>().ok().map(|v| (v / cur.unit as f64, d))))
}

/// Rates for every currency the ETFs pay in.
async fn won_rates(db: &PgPool, etfs: &[Etf]) -> anyhow::Result<BTreeMap<String, (f64, NaiveDate)>> {
    let mut rates = BTreeMap::new();
    for etf in etfs {
        let code = etf.currency().to_string();
        if !rates.contains_key(&code)
            && let Some(rate) = won_rate(db, &code).await?
        {
            rates.insert(code, rate);
        }
    }
    Ok(rates)
}

/// Withholding rate in percent: 15% US tax on US-listed ETFs (Korea-US tax
/// treaty), 15.4% 배당소득세 on won-paying (Korea-listed) ETFs.
pub fn tax_pct(currency: &str) -> f64 {
    if currency == "KRW" { 15.4 } else { 15.0 }
}

/// How often an ETF pays, from the median gap between its last payments:
/// (label, payments per year). None with fewer than two payments.
pub fn frequency(payments: &[Payment]) -> Option<(&'static str, u32)> {
    let recent = &payments[payments.len().saturating_sub(13)..];
    let mut gaps: Vec<i64> = recent.windows(2).map(|w| (w[1].paid - w[0].paid).num_days()).collect();
    if gaps.is_empty() {
        return None;
    }
    gaps.sort_unstable();
    let gap = gaps[gaps.len() / 2];
    Some(match gap {
        ..=10 => ("주배당", 52),
        11..=45 => ("월배당", 12),
        46..=120 => ("분기배당", 4),
        121..=240 => ("반기배당", 2),
        _ => ("연 1회", 1),
    })
}

/// "$0.4012" for USD, "120원" for KRW, "0.35 EUR" otherwise; `max` decimals,
/// trailing zeros dropped down to two.
pub fn money(value: f64, currency: &str, max: usize) -> String {
    if currency == "KRW" {
        return format!("{}원", fmt_num(value, 0));
    }
    let mut text = fmt_num(value, max);
    if let Some(dot) = text.find('.') {
        while text.len() > dot + 3 && text.ends_with('0') {
            text.pop();
        }
    }
    if currency == "USD" { format!("${text}") } else { format!("{text} {currency}") }
}

fn won(value: f64) -> String {
    format!("{}원", fmt_num(value, 0))
}

fn pct_change(from: f64, to: f64) -> Option<Value> {
    if from <= 0.0 {
        return None;
    }
    let pct = (to - from) / from * 100.0;
    let dir = if pct >= 0.005 {
        "up"
    } else if pct <= -0.005 {
        "down"
    } else {
        "flat"
    };
    let sign = if dir == "up" { "+" } else { "" };
    Some(json!({"text": format!("{sign}{}%", fmt_num(pct, 2)), "dir": dir}))
}

/// Figures shared by the list, the detail page and the hub panel.
pub struct Stats<'a> {
    pub latest: Option<&'a Payment>,
    /// Announced payments not paid yet, soonest first.
    pub upcoming: Vec<&'a Payment>,
    /// Sum and count of payments in the 365 days up to today.
    pub ttm: f64,
    pub ttm_count: usize,
    /// Whether the history covers a full year (else the 12-month sum is short).
    pub full_year: bool,
    pub frequency: Option<(&'static str, u32)>,
}

pub fn stats(payments: &[Payment], today: NaiveDate) -> Stats<'_> {
    let since = today - Duration::days(365);
    let paid: Vec<&Payment> = payments.iter().filter(|p| p.paid <= today).collect();
    let window: Vec<&&Payment> = paid.iter().filter(|p| p.paid > since).collect();
    Stats {
        latest: paid.last().copied(),
        upcoming: payments.iter().filter(|p| p.paid > today).collect(),
        ttm: window.iter().map(|p| p.amount).sum(),
        ttm_count: window.len(),
        full_year: paid.first().is_some_and(|p| p.paid <= since),
        frequency: frequency(payments),
    }
}

/// Per-year totals, newest first. A year is partial when it is the current
/// year or the year of the first stored payment; growth is shown only
/// between two full years.
pub fn annual(payments: &[Payment], today: NaiveDate, rate: Option<f64>, currency: &str) -> Vec<Value> {
    let mut years: BTreeMap<i32, (usize, f64)> = BTreeMap::new();
    for p in payments.iter().filter(|p| p.paid <= today) {
        let e = years.entry(p.paid.year()).or_default();
        e.0 += 1;
        e.1 += p.amount;
    }
    // The first stored year counts as full when it has as many payments as
    // the ETF's frequency (history entered from January).
    let per_year = frequency(payments).map(|f| f.1 as usize).unwrap_or(usize::MAX);
    let first = years.iter().next().filter(|(_, (count, _))| *count < per_year).map(|(y, _)| *y);
    let partial = |y: i32| y == today.year() || Some(y) == first;
    let mut out: Vec<Value> = years
        .iter()
        .map(|(&y, &(count, total))| {
            let growth = years.get(&(y - 1)).filter(|_| !partial(y) && !partial(y - 1)).and_then(|prev| pct_change(prev.1, total));
            json!({
                "year": y,
                "count": count,
                "total": money(total, currency, 4),
                "won": rate.map(|r| won(total * r)),
                "growth": growth,
                "partial": partial(y),
                "current": y == today.year(),
            })
        })
        .collect();
    out.reverse();
    out
}

/// Bars for the last `n` payments in a 600 x 150 box (oldest left).
fn bars(payments: &[Payment], today: NaiveDate, currency: &str, n: usize) -> Option<Value> {
    let shown = &payments[payments.len().saturating_sub(n)..];
    let max = shown.iter().map(|p| p.amount).fold(0.0_f64, f64::max);
    if shown.len() < 2 || max <= 0.0 {
        return None;
    }
    let slot = 600.0 / shown.len() as f64;
    let width = (slot * 0.7).max(2.0);
    let bars: Vec<Value> = shown
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let h = (p.amount / max * 150.0).max(1.0);
            json!({
                "x": format!("{:.1}", i as f64 * slot + (slot - width) / 2.0),
                "y": format!("{:.1}", 150.0 - h),
                "w": format!("{width:.1}"),
                "h": format!("{h:.1}"),
                "label": format!("{} {}", p.paid, money(p.amount, currency, 6)),
                "upcoming": p.paid > today,
            })
        })
        .collect();
    Some(json!({
        "bars": bars,
        "max": money(max, currency, 4),
        "start": shown[0].paid.to_string(),
        "end": shown[shown.len() - 1].paid.to_string(),
        "count": shown.len(),
    }))
}

/// One row of the list table and the hub panel.
fn row(etf: &Etf, today: NaiveDate, rates: &BTreeMap<String, (f64, NaiveDate)>) -> Value {
    let currency = etf.currency();
    let s = stats(&etf.payments, today);
    let rate = rates.get(currency).map(|r| r.0).or(if currency == "KRW" { Some(1.0) } else { None });
    let net = 1.0 - tax_pct(currency) / 100.0;
    json!({
        "name": etf.name,
        "ticker": etf.ticker,
        "url": crate::routes::reverse("etf_detail", &[etf.ticker.clone()]).unwrap_or_default(),
        "frequency": s.frequency.map(|f| f.0),
        "latest": s.latest.map(|p| json!({
            "amount": money(p.amount, currency, 4),
            "paid": p.paid.to_string(),
            "record": p.record.map(|d| d.to_string()),
            "change": etf.payments.iter().rev().filter(|q| q.paid < p.paid).map(|q| q.amount).next().and_then(|prev| pct_change(prev, p.amount)),
        })),
        "next": s.upcoming.first().map(|p| json!({
            "amount": money(p.amount, currency, 4), "paid": p.paid.to_string(), "record": p.record.map(|d| d.to_string()),
        })),
        "ttm": (s.ttm_count > 0).then(|| money(s.ttm, currency, 4)),
        "ttm_count": s.ttm_count,
        "full_year": s.full_year,
        "ttm_won_net": rate.filter(|_| s.ttm_count > 0).map(|r| won(s.ttm * r * net)),
        "count": etf.payments.len(),
    })
}

/// Input for the dividend calculator script.
fn calc_entry(etf: &Etf, today: NaiveDate) -> Value {
    let s = stats(&etf.payments, today);
    json!({
        "ticker": etf.ticker,
        "name": etf.name,
        "currency": etf.currency(),
        "latest": s.latest.map(|p| p.amount),
        "per_year": s.frequency.map(|f| f.1),
        "ttm": (s.ttm_count > 0 && s.full_year).then_some(s.ttm),
        "tax": tax_pct(etf.currency()),
    })
}

fn calc_rates(rates: &BTreeMap<String, (f64, NaiveDate)>) -> Value {
    rates.iter().map(|(code, (r, _))| (code.clone(), json!((r * 100.0).round() / 100.0))).collect::<serde_json::Map<_, _>>().into()
}

fn rate_view(code: &str, rates: &BTreeMap<String, (f64, NaiveDate)>) -> Option<Value> {
    let (rate, date) = rates.get(code)?;
    let cur = fx::CURRENCIES.iter().find(|c| c.code == code)?;
    Some(json!({
        "code": code, "label": cur.label, "rate": fmt_num(*rate, 2), "date": date.to_string(),
        "url": crate::routes::reverse("exchange_rate_currency", &[cur.slug.to_string()]).unwrap_or_default(),
    }))
}

/// Recent and announced distributions across all ETFs, newest first.
fn recent_events(etfs: &[Etf], today: NaiveDate, limit: usize) -> Vec<Value> {
    let mut all: Vec<(&Etf, &Payment)> = etfs.iter().flat_map(|e| e.payments.iter().map(move |p| (e, p))).collect();
    all.sort_by(|a, b| b.1.paid.cmp(&a.1.paid).then(a.0.ticker.cmp(&b.0.ticker)));
    all.into_iter()
        .take(limit)
        .map(|(e, p)| {
            json!({
                "ticker": e.ticker,
                "url": crate::routes::reverse("etf_detail", &[e.ticker.clone()]).unwrap_or_default(),
                "record": p.record.map(|d| d.to_string()),
                "paid": p.paid.to_string(),
                "amount": money(p.amount, &p.currency, 6),
                "upcoming": p.paid > today,
            })
        })
        .collect()
}

/// Rows for the finance hub panel (ETFs with at least one payment).
pub async fn hub_rows(db: &PgPool, today: NaiveDate) -> anyhow::Result<Vec<Value>> {
    let etfs: Vec<Etf> = load(db).await?.into_iter().filter(|e| !e.payments.is_empty()).collect();
    let rates = won_rates(db, &etfs).await?;
    Ok(etfs.iter().map(|e| row(e, today, &rates)).collect())
}

pub async fn list(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let etfs = load(&app.db).await?;
    let rates = won_rates(&app.db, &etfs).await?;
    let rows: Vec<Value> = etfs.iter().map(|e| row(e, today, &rates)).collect();
    let with_data: Vec<&Etf> = etfs.iter().filter(|e| !e.payments.is_empty()).collect();
    let usd = rate_view("USD", &rates);
    render(
        app,
        &req,
        "etf_base.html",
        json!({
            "rows": rows,
            "tickers": with_data.iter().map(|e| e.ticker.clone()).collect::<Vec<_>>(),
            "events": recent_events(&etfs, today, 12),
            "calc": {"etfs": with_data.iter().map(|e| calc_entry(e, today)).collect::<Vec<_>>(), "rates": calc_rates(&rates), "selected": Value::Null},
            "usd": usd,
            "today": today.to_string(),
        }),
    )
    .await
}

pub async fn detail(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let ticker = req.route.param("ticker").to_string();
    let etfs = load(&app.db).await?;
    let etf = etfs.iter().find(|e| e.ticker == ticker).ok_or(AppError::NotFound)?;
    let currency = etf.currency().to_string();
    let mut rates = BTreeMap::new();
    if let Some(r) = won_rate(&app.db, &currency).await? {
        rates.insert(currency.clone(), r);
    }
    let rate = rates.get(&currency).map(|r| r.0).or(if currency == "KRW" { Some(1.0) } else { None });
    let tax = tax_pct(&currency);
    let net = 1.0 - tax / 100.0;
    let s = stats(&etf.payments, today);

    let history: Vec<Value> = etf
        .payments
        .iter()
        .enumerate()
        .rev()
        .map(|(i, p)| {
            json!({
                "record": p.record.map(|d| d.to_string()),
                "paid": p.paid.to_string(),
                "amount": money(p.amount, &currency, 6),
                "change": if i > 0 { pct_change(etf.payments[i - 1].amount, p.amount) } else { None },
                "won_net": rate.map(|r| won(p.amount * r * net)),
                "upcoming": p.paid > today,
            })
        })
        .collect();
    let annual_rows = annual(&etf.payments, today, rate, &currency);
    // Growth between the last two full years, for the summary.
    let growth = annual_rows
        .iter()
        .find(|y| !y["growth"].is_null())
        .map(|y| json!({"year": y["year"], "prev": y["year"].as_i64().unwrap_or(0) - 1, "growth": y["growth"], "total": y["total"]}));
    let annualized = match (s.latest, s.frequency) {
        (Some(p), Some((_, n))) => Some(p.amount * n as f64),
        _ => None,
    };
    let others: Vec<Value> = etfs
        .iter()
        .filter(|e| e.ticker != etf.ticker && !e.payments.is_empty())
        .map(|e| json!({"ticker": e.ticker, "name": e.name, "url": crate::routes::reverse("etf_detail", &[e.ticker.clone()]).unwrap_or_default()}))
        .collect();

    render(
        app,
        &req,
        "etf_detail.html",
        json!({
            "etf": {"name": etf.name, "ticker": etf.ticker, "description": etf.description},
            "currency": currency,
            "has_data": !etf.payments.is_empty(),
            "frequency": s.frequency.map(|f| json!({"label": f.0, "per_year": f.1})),
            "latest": s.latest.map(|p| json!({
                "amount": money(p.amount, &currency, 6),
                "paid": p.paid.to_string(),
                "record": p.record.map(|d| d.to_string()),
                "won": rate.map(|r| won(p.amount * r)),
                "won_net": rate.map(|r| won(p.amount * r * net)),
                "change": history.iter().find(|h| h["paid"] == p.paid.to_string()).and_then(|h| h.get("change")).cloned(),
            })),
            "upcoming": s.upcoming.iter().map(|p| json!({
                "amount": money(p.amount, &currency, 6), "paid": p.paid.to_string(), "record": p.record.map(|d| d.to_string()),
            })).collect::<Vec<_>>(),
            "ttm": (s.ttm_count > 0).then(|| json!({
                "amount": money(s.ttm, &currency, 4),
                "count": s.ttm_count,
                "full_year": s.full_year,
                "won_net": rate.map(|r| won(s.ttm * r * net)),
            })),
            "annualized": annualized.map(|a| money(a, &currency, 4)),
            "growth": growth,
            "first_paid": etf.payments.first().map(|p| p.paid.to_string()),
            "count": etf.payments.len(),
            "rate": rate_view(&currency, &rates),
            "tax": tax,
            "history": history,
            "annual": annual_rows,
            "chart": bars(&etf.payments, today, &currency, 24),
            "calc": {"etfs": [calc_entry(etf, today)], "rates": calc_rates(&rates), "selected": etf.ticker},
            "others": others,
            "today": today.to_string(),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn pay(paid: &str, amount: f64) -> Payment {
        Payment { record: None, paid: d(paid), amount, currency: "USD".into() }
    }

    #[test]
    fn frequency_from_gaps() {
        let monthly: Vec<Payment> = (1..=6).map(|m| pay(&format!("2026-{m:02}-05"), 0.4)).collect();
        assert_eq!(frequency(&monthly), Some(("월배당", 12)));
        let quarterly = vec![pay("2026-03-25", 0.6), pay("2026-06-25", 0.7), pay("2026-09-24", 0.7)];
        assert_eq!(frequency(&quarterly), Some(("분기배당", 4)));
        let weekly = vec![pay("2026-11-06", 0.1), pay("2026-11-13", 0.1), pay("2026-11-20", 0.1)];
        assert_eq!(frequency(&weekly), Some(("주배당", 52)));
        assert_eq!(frequency(&[pay("2026-01-05", 0.4)]), None);
    }

    #[test]
    fn money_formats() {
        assert_eq!(money(0.401234, "USD", 4), "$0.4012");
        assert_eq!(money(0.4, "USD", 6), "$0.40");
        assert_eq!(money(1.25, "USD", 6), "$1.25");
        assert_eq!(money(120.0, "KRW", 4), "120원");
        assert_eq!(money(0.35, "EUR", 4), "0.35 EUR");
    }

    #[test]
    fn stats_and_annual() {
        let today = d("2026-12-13");
        let mut p: Vec<Payment> = Vec::new();
        for y in 2024..=2026 {
            for m in 1..=12 {
                p.push(pay(&format!("{y}-{m:02}-05"), if y == 2025 { 0.5 } else { 0.4 }));
            }
        }
        p.push(pay("2027-01-05", 0.45));
        let s = stats(&p, today);
        assert_eq!(s.latest.unwrap().paid, d("2026-12-05"));
        assert_eq!(s.upcoming.len(), 1);
        assert_eq!(s.ttm_count, 12);
        assert!((s.ttm - 4.8).abs() < 1e-9);
        assert!(s.full_year);
        let years = annual(&p, today, Some(1400.0), "USD");
        assert_eq!(years.len(), 3);
        assert_eq!(years[0]["year"], 2026);
        assert_eq!(years[0]["partial"], true);
        assert!(years[0]["growth"].is_null(), "current year has no growth");
        // 2024 starts in January with 12 payments: full, so 2025 shows growth.
        assert_eq!(years[1]["growth"]["text"], "+25.00%");
        assert_eq!(years[2]["partial"], false);
        assert_eq!(years[1]["total"], "$6.00");
        assert_eq!(years[1]["won"], "8,400원");
    }

    #[test]
    fn growth_between_full_years() {
        let today = d("2026-12-13");
        let p = vec![pay("2023-12-01", 0.3), pay("2024-06-01", 1.0), pay("2025-06-01", 1.1)];
        let years = annual(&p, today, None, "USD");
        let y2025 = years.iter().find(|y| y["year"] == 2025).unwrap();
        assert_eq!(y2025["growth"]["text"], "+10.00%");
        assert_eq!(y2025["growth"]["dir"], "up");
    }

    #[test]
    fn short_history_is_not_full_year() {
        let p = [pay("2026-10-05", 0.4), pay("2026-11-05", 0.4)];
        let s = stats(&p, d("2026-12-13"));
        assert!(!s.full_year);
        assert_eq!(s.ttm_count, 2);
    }
}
