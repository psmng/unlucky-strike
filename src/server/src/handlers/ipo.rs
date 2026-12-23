//! 공모주 pages: the subscription calendar (/projects/ipo/) and one page per
//! offering (/projects/ipo/<corp_code>/), from OpenDART registration filings.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::util::today_kst;

#[derive(sqlx::FromRow)]
struct Row {
    receipt_no: String,
    corp_code: String,
    company_name: String,
    subscription_start: NaiveDate,
    subscription_end: NaiveDate,
    payment_date: Option<NaiveDate>,
    announcement_date: Option<NaiveDate>,
    allotment_date: Option<NaiveDate>,
    corp_cls: String,
    details: String,
    updated_at: DateTime<Utc>,
    withdrawn_on: Option<NaiveDate>,
    terms_receipt: String,
    terms: String,
    result_receipt: String,
    result: String,
}

/// Static query text: the IPO columns as `Row`, then the rest of the query.
macro_rules! select_ipo {
    ($rest:literal) => {
        concat!(
            "SELECT receipt_no, corp_code, company_name, subscription_start, subscription_end, payment_date,
             announcement_date, allotment_date, corp_cls, details::text, updated_at, withdrawn_on, terms_receipt, terms::text,
             result_receipt, result::text FROM projects_ipoevent ",
            $rest
        )
    };
}

/// "15000" / "15,000" -> "15,000"; anything else (ranges, "-") as written.
pub fn pretty_number(text: &str) -> String {
    let digits: String = text.chars().filter(|c| *c != ',').collect();
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) && digits.len() <= 18 {
        crate::fx::fmt_num(digits.parse::<f64>().unwrap_or(0.0), 0)
    } else {
        text.to_string()
    }
}

/// Number in a filing field, if it is a plain number.
fn number(text: &str) -> Option<f64> {
    let digits: String = text.chars().filter(|c| *c != ',').collect();
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then(|| digits.parse().ok()).flatten()
}

/// 청약 예정 / 청약 중 / 청약 마감, with days until the subscription starts.
pub fn status(start: NaiveDate, end: NaiveDate, today: NaiveDate) -> (&'static str, &'static str, Option<i64>) {
    if today < start {
        ("upcoming", "청약 예정", Some((start - today).num_days()))
    } else if today <= end {
        ("open", "청약 중", None)
    } else {
        ("closed", "청약 마감", None)
    }
}

fn market(cls: &str) -> &'static str {
    match cls {
        "Y" => "유가증권시장",
        "K" => "코스닥",
        "N" => "코넥스",
        _ => "비상장(상장 예정)",
    }
}

fn pretty_rows(rows: &Value, numeric: &[&str]) -> Vec<Value> {
    rows.as_array()
        .map(|list| {
            list.iter()
                .map(|r| {
                    let mut r = r.clone();
                    for key in numeric {
                        if let Some(text) = r.get(*key).and_then(|v| v.as_str()).map(String::from) {
                            r[*key] = json!(pretty_number(&text));
                        }
                    }
                    r
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Final price and what became of the offering, from its later filings.
fn outcome(row: &Row, securities: &mut [Value]) -> Value {
    let parsed = |text: &str| serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!({}));
    let (terms, result) = (parsed(&row.terms), parsed(&row.result));
    let won = |v: &Value| v.as_i64().map(|n| crate::fx::fmt_num(n as f64, 0));
    // The result report repeats the final price, should that filing be missing.
    let final_price = if terms["final"] == true { terms["price"].as_i64() } else { None }.or(result["price"].as_i64());
    if let (Some(first), Some(price)) = (securities.first_mut(), final_price) {
        first["price"] = json!(crate::fx::fmt_num(price as f64, 0));
        match (won(&terms["count"]), won(&terms["total"])) {
            (Some(count), Some(total)) if terms["final"] == true => {
                first["count"] = json!(count);
                first["total"] = json!(total);
            }
            // Shares can change with the price; an old total would be wrong.
            _ => first["total"] = json!(""),
        }
    }
    let band = terms["band"].as_array().and_then(|b| Some((b.first()?.as_i64()?, b.get(1)?.as_i64()?)));
    let listing = result["listing"].as_str().and_then(|d| d.parse::<NaiveDate>().ok());
    json!({
        "final": final_price.is_some(),
        "band": band.map(|(low, high)| format!("{}~{}", crate::fx::fmt_num(low as f64, 0), crate::fx::fmt_num(high as f64, 0))),
        // Where the final price sits against the range it was sought in.
        "band_note": band.zip(final_price).map(|((low, high), price)| match price {
            p if p < low => format!("하단보다 {}% 낮음", crate::fx::fmt_num((low - p) as f64 / low as f64 * 100.0, 1)),
            p if p > high => format!("상단보다 {}% 높음", crate::fx::fmt_num((p - high) as f64 / high as f64 * 100.0, 1)),
            p if p == high => "상단".to_string(),
            p if p == low => "하단".to_string(),
            _ => "범위 안".to_string(),
        }),
        "listing": listing.map(|d| d.to_string()),
        "result": result["competition"].as_f64().map(|ratio| json!({
            "competition": crate::fx::fmt_num(ratio, 2),
            "cases": won(&result["cases"]),
            "subscribed": won(&result["subscribed"]),
            "offered": won(&result["offered"]),
            "allotted": won(&result["allotted"]),
            "lockup": result["lockup"].as_f64().map(|p| crate::fx::fmt_num(p, 2)),
            "url": dart_url(&row.result_receipt),
        })),
    })
}

fn dart_url(receipt_no: &str) -> String {
    format!("https://dart.fss.or.kr/dsaf001/main.do?rcpNo={receipt_no}")
}

fn view(row: &Row, today: NaiveDate) -> Value {
    let details: Value = serde_json::from_str(&row.details).unwrap_or_else(|_| json!({}));
    let (state, state_label, days) = match row.withdrawn_on {
        Some(_) => ("withdrawn", "공모 철회", None),
        None => status(row.subscription_start, row.subscription_end, today),
    };
    let mut securities = pretty_rows(&details["securities"], &["count", "face_value", "price", "total"]);
    let outcome = outcome(row, &mut securities);
    let price = securities.first().and_then(|s| s["price"].as_str()).unwrap_or("").to_string();
    let price_value = number(&price);
    let is_final = outcome["final"] == true;
    // What a list or a title says about the price.
    let price_text = match outcome["band"].as_str() {
        Some(band) if !is_final => band.to_string(),
        _ => price.clone(),
    };
    // The stored market is from before the listing, so it says nothing after it.
    let listed = outcome["listing"].as_str().and_then(|d| d.parse::<NaiveDate>().ok()).is_some_and(|day| day <= today);
    let market = match state {
        "withdrawn" => "비상장",
        _ if listed => "",
        _ => market(&row.corp_cls),
    };
    let latest = if is_final && !row.terms_receipt.is_empty() { &row.terms_receipt } else { &row.receipt_no };
    json!({
        "receipt_no": row.receipt_no,
        "corp_code": row.corp_code,
        "name": row.company_name,
        "url": crate::routes::reverse("ipo_detail", &[row.corp_code.clone()]).unwrap_or_default(),
        "dart_url": dart_url(latest),
        "start": row.subscription_start.to_string(),
        "end": row.subscription_end.to_string(),
        "payment": row.payment_date.map(|d| d.to_string()),
        "announcement": row.announcement_date.map(|d| d.to_string()),
        "allotment": row.allotment_date.map(|d| d.to_string()),
        "state": state,
        "state_label": state_label,
        "days": days,
        "withdrawn_on": row.withdrawn_on.map(|d| d.to_string()),
        "market": market,
        "price": price,
        "price_text": price_text,
        "price_value": price_value,
        // Margin for 10 shares at the usual 50% rate (FAQ example).
        "margin_10": price_value.map(|p| crate::fx::fmt_num(p * 10.0 * 0.5, 0)),
        "outcome": outcome,
        "securities": securities,
        "underwriters": pretty_rows(&details["underwriters"], &["count", "amount"]),
        "lead": details["underwriters"].as_array().and_then(|u| u.first()).and_then(|u| u["name"].as_str()).unwrap_or("").to_string(),
        "fund_usage": pretty_rows(&details["fund_usage"], &["amount"]),
        // A filing without selling shareholders has one row of dashes.
        "sellers": pretty_rows(&details["sellers"], &["before", "sold", "after"]).into_iter().filter(|s| s["holder"] != "-").collect::<Vec<_>>(),
        "updated": row.updated_at.with_timezone(&*crate::util::KST).format("%Y-%m-%d").to_string(),
    })
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let upcoming: Vec<Row> =
        sqlx::query_as(select_ipo!("WHERE subscription_end >= $1 AND withdrawn_on IS NULL ORDER BY subscription_start, company_name"))
            .bind(today)
            .fetch_all(&app.db)
            .await?;
    let past: Vec<Row> = sqlx::query_as(select_ipo!(
        "WHERE subscription_end < $1 OR withdrawn_on IS NOT NULL ORDER BY subscription_start DESC, company_name LIMIT 40"
    ))
    .bind(today)
    .fetch_all(&app.db)
    .await?;
    let synced: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT last_synced_at FROM projects_financecalendarsync WHERE id = 1").fetch_optional(&app.db).await?;
    render(
        app,
        &req,
        "ipo.html",
        json!({
            "upcoming": upcoming.iter().map(|r| view(r, today)).collect::<Vec<_>>(),
            "past": past.iter().map(|r| view(r, today)).collect::<Vec<_>>(),
            "synced_at": synced.map(|(t,)| t.with_timezone(&*crate::util::KST).format("%Y-%m-%d %H:%M").to_string()),
            "today": today.to_string(),
        }),
    )
    .await
}

pub async fn detail(app: &Shared, req: Req) -> HandlerResult {
    let corp_code = req.route.param("corp_code").to_string();
    if corp_code.len() != 8 || !corp_code.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::NotFound);
    }
    let today = today_kst();
    let row: Row = sqlx::query_as(select_ipo!("WHERE corp_code = $1 ORDER BY subscription_start DESC, receipt_no DESC LIMIT 1"))
        .bind(&corp_code)
        .fetch_optional(&app.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let others: Vec<Row> = sqlx::query_as(select_ipo!(
        "WHERE corp_code <> $1 AND subscription_end >= $2 AND withdrawn_on IS NULL
         ORDER BY subscription_start, company_name LIMIT 10"
    ))
    .bind(&corp_code)
    .bind(today - chrono::Duration::days(14))
    .fetch_all(&app.db)
    .await?;
    render(
        app,
        &req,
        "ipo_detail.html",
        json!({
            "ipo": view(&row, today),
            "others": others.iter().map(|r| view(r, today)).collect::<Vec<_>>(),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_filing_numbers() {
        assert_eq!(pretty_number("15000"), "15,000");
        assert_eq!(pretty_number("1,000,000"), "1,000,000");
        assert_eq!(pretty_number("12,000~14,000"), "12,000~14,000");
        assert_eq!(pretty_number("-"), "-");
        assert_eq!(number("15,000"), Some(15000.0));
        assert_eq!(number("미정"), None);
    }

    fn row(terms: Value, result: Value) -> Row {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        Row {
            receipt_no: "20261201000242".into(),
            corp_code: "01135039".into(),
            company_name: "데스틴파워".into(),
            subscription_start: d("2026-12-11"),
            subscription_end: d("2026-12-14"),
            payment_date: Some(d("2026-12-16")),
            announcement_date: None,
            allotment_date: None,
            corp_cls: "E".into(),
            details: json!({"securities": [{"kind": "보통주", "count": "2,200,000", "price": "8,000", "total": "17,600,000,000"}]})
                .to_string(),
            updated_at: Utc::now(),
            withdrawn_on: None,
            terms_receipt: "20261210000521".into(),
            terms: terms.to_string(),
            result_receipt: "20261216000247".into(),
            result: result.to_string(),
        }
    }

    #[test]
    fn a_final_price_replaces_the_bottom_of_the_range() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        // Before the price is set the range is shown, never its bottom as the price.
        let open = view(&row(json!({"final": false, "price": 8000, "band": [8000, 11000]}), json!({})), today);
        assert_eq!((&open["price_text"], &open["outcome"]["final"]), (&json!("8,000~11,000"), &json!(false)));
        let terms = json!({"final": true, "price": 6000, "count": 2000000, "total": 12000000000_i64, "band": [8000, 11000]});
        let result = json!({"price": 6000, "competition": 41.38, "cases": 31646, "subscribed": 20689110, "offered": 500000,
            "allotted": 500000, "lockup": 42.93, "listing": "2026-12-22"});
        let done = view(&row(terms, result.clone()), today);
        assert_eq!((&done["price_text"], &done["price_value"]), (&json!("6,000"), &json!(6000.0)));
        assert_eq!(done["securities"][0]["count"], "2,000,000");
        assert_eq!(done["securities"][0]["total"], "12,000,000,000");
        assert_eq!(done["outcome"]["band_note"], "하단보다 25.0% 낮음");
        assert_eq!(done["outcome"]["result"]["competition"], "41.38");
        assert_eq!((&open["market"], &done["market"]), (&json!("비상장(상장 예정)"), &json!("")), "listed the day before");
        assert!(done["dart_url"].as_str().unwrap().ends_with("20261210000521"));
        // The result report alone still gives the price, but not a total.
        let late = view(&row(json!({"final": true}), result), today);
        assert_eq!((&late["price"], &late["securities"][0]["total"]), (&json!("6,000"), &json!("")));
        let mut gone = row(json!({}), json!({}));
        gone.withdrawn_on = Some(today);
        assert_eq!(view(&gone, today)["state"], "withdrawn");
    }

    #[test]
    fn labels_subscription_status() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(status(d("2026-12-09"), d("2026-12-10"), d("2026-12-06")), ("upcoming", "청약 예정", Some(3)));
        assert_eq!(status(d("2026-12-09"), d("2026-12-10"), d("2026-12-10")).0, "open");
        assert_eq!(status(d("2026-12-09"), d("2026-12-10"), d("2026-12-11")).0, "closed");
    }
}
