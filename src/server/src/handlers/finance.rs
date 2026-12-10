use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::fx;
use crate::jobs::dart;
use crate::jobs::macro_data::MACRO_METRICS;
use crate::util::{kst, today_kst};

#[derive(Serialize)]
pub struct Observation {
    pub value: String,
    pub observed_on: String,
    pub fetched_at: String,
}

/// Every macro metric with its latest stored observation (or none).
pub async fn macro_metrics_with_latest(db: &PgPool) -> anyhow::Result<Vec<serde_json::Value>> {
    // One index lookup per metric (unique index on metric, observed_on)
    // instead of sorting the whole table: this runs on every home page view.
    let rows: Vec<(String, NaiveDate, Decimal, DateTime<Utc>)> = sqlx::query_as(
        "SELECT m.metric, o.observed_on, o.value, o.fetched_at
         FROM unnest($1::text[]) AS m(metric)
         CROSS JOIN LATERAL (SELECT observed_on, value, fetched_at FROM projects_macroobservation
                             WHERE metric = m.metric ORDER BY observed_on DESC LIMIT 1) o",
    )
    .bind(MACRO_METRICS.iter().map(|m| m.code.to_string()).collect::<Vec<_>>())
    .fetch_all(db)
    .await?;
    Ok(MACRO_METRICS
        .iter()
        .map(|m| {
            let obs = rows.iter().find(|r| r.0 == m.code).map(|(_, observed_on, value, fetched_at)| Observation {
                value: value.to_string(),
                observed_on: observed_on.to_string(),
                fetched_at: kst(fetched_at),
            });
            json!({
                "code": m.code, "name": m.name, "unit": m.unit, "provider": m.provider,
                "source_url": m.source_url, "observation": obs,
            })
        })
        .collect())
}

/// Macro metrics (except the won/dollar rate, which the FX quotes cover) with
/// their latest observation and the change from the one before.
async fn macro_with_change(db: &PgPool) -> anyhow::Result<Vec<serde_json::Value>> {
    let rows: Vec<(String, NaiveDate, Decimal, i64)> = sqlx::query_as(
        "SELECT m.metric, o.observed_on, o.value, o.rn
         FROM unnest($1::text[]) AS m(metric)
         CROSS JOIN LATERAL (SELECT observed_on, value, row_number() OVER (ORDER BY observed_on DESC) AS rn
                             FROM (SELECT observed_on, value FROM projects_macroobservation
                                   WHERE metric = m.metric ORDER BY observed_on DESC LIMIT 2) last2) o",
    )
    .bind(MACRO_METRICS.iter().map(|m| m.code.to_string()).collect::<Vec<_>>())
    .fetch_all(db)
    .await?;
    let num = |d: &Decimal| d.to_string().parse::<f64>().unwrap_or(0.0);
    Ok(MACRO_METRICS
        .iter()
        .filter(|m| m.code != "usd_krw")
        .map(|m| {
            let latest = rows.iter().find(|r| r.0 == m.code && r.3 == 1);
            let previous = rows.iter().find(|r| r.0 == m.code && r.3 == 2);
            json!({
                "name": m.name, "unit": m.unit, "provider": m.provider, "source_url": m.source_url,
                "url": match m.code {
                    "bok_base_rate" => crate::routes::reverse("interest_rates", &[]),
                    "wti_oil" | "brent_oil" => crate::routes::reverse("oil_price", &[]),
                    _ => None,
                },
                "value": latest.map(|r| fx::fmt_num(num(&r.2), 2)),
                "date": latest.map(|r| r.1.to_string()),
                "change": match (latest, previous) {
                    (Some(l), Some(p)) => Some(fx::change_of(num(&p.2), num(&l.2))),
                    _ => None,
                },
            })
        })
        .collect())
}

/// Latest stored disclosures and when they were collected (KST).
async fn stored_disclosures(db: &PgPool) -> anyhow::Result<(Vec<dart::Disclosure>, Option<String>)> {
    let rows: Vec<(String, String, String, String, String, NaiveDate)> = sqlx::query_as(
        "SELECT receipt_no, corp_code, corp_cls, company_name, report_name, receipt_date
         FROM projects_disclosure ORDER BY receipt_no DESC LIMIT 20",
    )
    .fetch_all(db)
    .await?;
    let fetched: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_disclosure HAVING max(fetched_at) IS NOT NULL").fetch_optional(db).await?;
    let list = rows
        .into_iter()
        .map(|(receipt_no, corp_code, corp_cls, company_name, report_name, receipt_date)| {
            dart::Record { receipt_no, corp_code, corp_cls, company_name, report_name, receipt_date }.view()
        })
        .collect();
    Ok((list, fetched.map(|f| f.0.with_timezone(&*crate::util::KST).format("%Y-%m-%d %H:%M").to_string())))
}

pub async fn dashboard(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let calendar_end = today + chrono::Duration::days(90);
    let mut events: Vec<(NaiveDate, String, serde_json::Value)> = Vec::new();

    #[allow(clippy::type_complexity)]
    let ipos: Vec<(String, String, NaiveDate, NaiveDate, Option<NaiveDate>, Option<NaiveDate>, Option<NaiveDate>, String)> = sqlx::query_as(
        "SELECT receipt_no, company_name, subscription_start, subscription_end, payment_date, announcement_date, allotment_date, corp_code
         FROM projects_ipoevent WHERE subscription_end >= $1 AND subscription_start <= $2
         ORDER BY subscription_start, company_name",
    )
    .bind(today)
    .bind(calendar_end)
    .fetch_all(&app.db)
    .await?;
    for (receipt_no, company, start, end, payment, announcement, allotment, corp_code) in ipos {
        events.push((
            start,
            company.clone(),
            json!({
                "date": start.to_string(),
                "title": company,
                "kind": "공모주 청약",
                "url": crate::routes::reverse("ipo_detail", &[corp_code]).unwrap_or_default(),
                "period_start": start.to_string(),
                "period_end": end.to_string(),
                "payment_date": payment.map(|d| d.to_string()),
                "announcement_date": announcement.map(|d| d.to_string()),
                "allotment_date": allotment.map(|d| d.to_string()),
                "source_url": format!("https://dart.fss.or.kr/dsaf001/main.do?rcpNo={receipt_no}"),
                "source_name": "OpenDART",
            }),
        ));
    }

    let dividends: Vec<(String, String, Decimal, NaiveDate, Option<NaiveDate>, String)> = sqlx::query_as(
        "SELECT e.name, e.ticker, d.amount, d.paid_date, d.record_date, c.code
         FROM projects_dividend d JOIN projects_etf e ON e.id = d.etf_id JOIN projects_currency c ON c.id = d.currency_id
         WHERE d.paid_date BETWEEN $1 AND $2 OR d.record_date BETWEEN $1 AND $2 ORDER BY d.id",
    )
    .bind(today)
    .bind(calendar_end)
    .fetch_all(&app.db)
    .await?;
    for (name, ticker, amount, paid, record, currency) in dividends {
        let source_url = crate::routes::reverse("etf_detail", &[ticker]).unwrap_or_default();
        let mut push = |date: NaiveDate, kind: &str| {
            events.push((
                date,
                name.clone(),
                json!({
                    "date": date.to_string(), "title": name, "kind": kind,
                    "amount": amount.to_string(), "currency": currency,
                    "source_url": source_url, "source_name": "등록 배당 데이터",
                }),
            ));
        };
        if let Some(record) = record.filter(|d| *d >= today && *d <= calendar_end) {
            push(record, "배당 기준일");
        }
        if paid >= today && paid <= calendar_end {
            push(paid, "배당 지급일");
        }
    }
    events.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let calendar_events: Vec<serde_json::Value> = events.into_iter().map(|e| e.2).collect();

    let sync: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT last_synced_at FROM projects_financecalendarsync WHERE id = 1").fetch_optional(&app.db).await?;
    let has_key = !app.config.dart_api_key.is_empty();
    let calendar_state = if sync.is_some() {
        "ready"
    } else if !has_key {
        "not_configured"
    } else {
        "not_collected"
    };
    let calendar_synced_at = sync.map(|(t,)| t.with_timezone(&*crate::util::KST).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();

    let (disclosures, disclosures_at) = stored_disclosures(&app.db).await?;
    let disclosure_state = if !disclosures.is_empty() {
        "ready"
    } else if disclosures_at.is_some() {
        "empty"
    } else if has_key {
        "not_collected"
    } else {
        "not_configured"
    };
    let page = json!({
        "disclosure_state": disclosure_state,
        "disclosures": disclosures,
        "disclosure_retrieved_at": disclosures_at.unwrap_or_default(),
        "calendar_events": calendar_events,
        "calendar_synced_at": calendar_synced_at,
        "calendar_state": calendar_state,
        "macro_metrics": macro_with_change(&app.db).await?,
        "fx_quotes": fx_quotes(&app.db).await?.into_iter().take(8).collect::<Vec<_>>(),
        "market_cards": crate::handlers::markets::index_quotes(&app.db).await?,
        "seoul_subs": crate::handlers::realestate::open_in_area(&app.db, "서울", 8).await?,
        "today": today.to_string(),
    });
    render(app, &req, "finance-dashboard.html", page).await
}

pub async fn etf_list(app: &Shared, req: Req) -> HandlerResult {
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT name, ticker, description FROM projects_etf ORDER BY id").fetch_all(&app.db).await?;
    let etf_list: Vec<_> =
        rows.into_iter().map(|(name, ticker, description)| json!({"name": name, "ticker": ticker, "description": description})).collect();
    render(app, &req, "etf_base.html", json!({"etf_list": etf_list})).await
}

pub async fn etf_detail(app: &Shared, req: Req) -> HandlerResult {
    let ticker = req.route.param("ticker").to_string();
    let (id, name, description): (i64, String, String) =
        sqlx::query_as("SELECT id::int8, name, description FROM projects_etf WHERE ticker = $1")
            .bind(&ticker)
            .fetch_optional(&app.db)
            .await?
            .ok_or(AppError::NotFound)?;
    let rows: Vec<(NaiveDate, Decimal, String)> = sqlx::query_as(
        "SELECT d.paid_date, d.amount, c.code FROM projects_dividend d JOIN projects_currency c ON c.id = d.currency_id
         WHERE d.etf_id = $1 ORDER BY d.paid_date, d.id",
    )
    .bind(id as i32)
    .fetch_all(&app.db)
    .await?;
    let labels: Vec<String> = rows.iter().map(|r| r.0.format("%Y-%m-%d").to_string()).collect();
    let amounts: Vec<f64> = rows.iter().map(|r| r.1.to_string().parse::<f64>().unwrap_or(0.0)).collect();
    let currency = rows.first().map(|r| r.2.clone()).unwrap_or_else(|| "USD".into());
    render(
        app,
        &req,
        "etf_detail.html",
        json!({
            "etf": {"name": name, "ticker": ticker, "description": description},
            "labels": labels,
            "amounts": amounts,
            "currency": currency,
        }),
    )
    .await
}

/// Observations of the given exchange-rate metrics since `since`, grouped by
/// metric and sorted by date (one query for any number of currencies).
async fn fx_series(
    db: &PgPool,
    currencies: &[&'static fx::Currency],
    since: NaiveDate,
) -> anyhow::Result<Vec<(&'static fx::Currency, Vec<(NaiveDate, f64)>)>> {
    let metrics: Vec<String> = currencies.iter().map(|c| c.metric()).collect();
    let rows: Vec<(String, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT metric, observed_on, value FROM projects_macroobservation
         WHERE metric = ANY($1) AND observed_on >= $2 ORDER BY metric, observed_on",
    )
    .bind(&metrics)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(currencies
        .iter()
        .map(|c| {
            let metric = c.metric();
            let series =
                rows.iter().filter(|r| r.0 == metric).filter_map(|r| r.2.to_string().parse::<f64>().ok().map(|v| (r.1, v))).collect();
            (*c, series)
        })
        .collect())
}

#[derive(Serialize)]
pub struct FxQuote {
    currency: fx::CurrencyView,
    value: f64,
    rate: String,
    date: String,
    change: Option<fx::Change>,
    sparkline: String,
}

/// Rates for the converter script: [{slug, code, name, unit, decimals, value}].
fn converter(quotes: &[FxQuote]) -> serde_json::Value {
    json!(
        quotes
            .iter()
            .map(|q| json!({
                "slug": q.currency.slug, "code": q.currency.code, "name": q.currency.name,
                "unit": q.currency.unit, "decimals": q.currency.decimals, "value": q.value,
            }))
            .collect::<Vec<_>>()
    )
}

fn quote(cur: &fx::Currency, s: &fx::Summary) -> FxQuote {
    FxQuote {
        currency: cur.view(),
        value: s.value,
        rate: s.rate.clone(),
        date: s.date.clone(),
        change: s.change.clone(),
        sparkline: s.sparkline.clone(),
    }
}

/// Latest quote for every covered currency (hub table and "other currencies").
pub async fn fx_quotes(db: &PgPool) -> anyhow::Result<Vec<FxQuote>> {
    let all: Vec<&'static fx::Currency> = fx::CURRENCIES.iter().collect();
    let series = fx_series(db, &all, today_kst() - chrono::Duration::days(45)).await?;
    Ok(series.into_iter().filter_map(|(c, s)| fx::summarize(&s).map(|sum| quote(c, &sum))).collect())
}

pub async fn exchange_rates(app: &Shared, req: Req) -> HandlerResult {
    let quotes = fx_quotes(&app.db).await?;
    let latest_date = quotes.iter().map(|q| q.date.clone()).max().unwrap_or_default();
    let missing: Vec<fx::CurrencyView> =
        fx::CURRENCIES.iter().filter(|c| !quotes.iter().any(|q| q.currency.slug == c.slug)).map(|c| c.view()).collect();
    render(
        app,
        &req,
        "exchange-rate.html",
        json!({"converter": converter(&quotes), "quotes": quotes, "missing": missing, "latest_date": latest_date, "has_key": !app.config.ecos_api_key.is_empty()}),
    )
    .await
}

pub async fn exchange_rate(app: &Shared, req: Req) -> HandlerResult {
    let slug = req.route.param("currency").to_string();
    let cur = fx::currency(&slug).ok_or(AppError::NotFound)?;
    let series = fx_series(&app.db, &[cur], today_kst() - chrono::Duration::days(400)).await?.pop().map(|s| s.1).unwrap_or_default();
    let summary = fx::summarize(&series);
    let (to_won, from_won) = summary.as_ref().map(|s| fx::amount_tables(cur, s.value)).unwrap_or_default();
    let quotes = fx_quotes(&app.db).await?;
    let converter = converter(&quotes);
    let others: Vec<FxQuote> = quotes.into_iter().filter(|q| q.currency.slug != cur.slug).collect();
    render(
        app,
        &req,
        "exchange-rate-currency.html",
        json!({
            "currency": cur.view(),
            "summary": summary,
            "to_won": to_won,
            "from_won": from_won,
            "others": others,
            "converter": converter,
            "spread": fx::CASH_SPREAD_PCT,
            "hundred_won": summary.as_ref().map(|s| fx::fmt_num(s.value * 100.0 / cur.unit as f64, 0)),
            "has_key": !app.config.ecos_api_key.is_empty(),
        }),
    )
    .await
}

/// "1만엔 얼마": one foreign amount in won (only the amounts each currency lists).
pub async fn exchange_rate_amount(app: &Shared, req: Req) -> HandlerResult {
    let cur = fx::currency(req.route.param("currency")).ok_or(AppError::NotFound)?;
    let amount: u64 = req.route.param("amount").parse().map_err(|_| AppError::NotFound)?;
    if !cur.has_amount(amount) {
        return Err(AppError::NotFound);
    }
    let series = fx_series(&app.db, &[cur], today_kst() - chrono::Duration::days(400)).await?.pop().map(|s| s.1).unwrap_or_default();
    let view = fx::amount_view(cur, amount, &series);
    let summary = fx::summarize(&series);
    let chart = summary.as_ref().and_then(|s| s.charts.iter().find(|c| c.key == "3m").cloned());
    let per_unit = series.last().map(|p| p.1 / cur.unit as f64);
    // Same currency, other amounts; and the same amount in other currencies that list it.
    let amounts: Vec<serde_json::Value> = cur
        .amounts
        .iter()
        .filter(|a| **a != amount)
        .map(|a| {
            json!({
                "name": cur.amount_name(*a),
                "url": cur.amount_url(*a),
                "won": per_unit.map(|r| { let w = r * *a as f64; fx::fmt_num(w, if w < 100.0 { 2 } else { 0 }) }),
            })
        })
        .collect();
    let siblings: Vec<serde_json::Value> = fx::CURRENCIES
        .iter()
        .filter(|c| c.slug != cur.slug && c.has_amount(amount))
        .take(8)
        .map(|c| json!({"name": c.amount_name(amount), "url": c.amount_url(amount)}))
        .collect();
    render(
        app,
        &req,
        "exchange-rate-amount.html",
        json!({
            "currency": cur.view(),
            "view": view,
            "chart": chart,
            "per_unit": per_unit,
            "amounts": amounts,
            "siblings": siblings,
            "spread": fx::CASH_SPREAD_PCT,
            "has_key": !app.config.ecos_api_key.is_empty(),
        }),
    )
    .await
}
