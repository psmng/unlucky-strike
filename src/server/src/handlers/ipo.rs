//! 공모주 pages: the subscription calendar (/projects/ipo/) and one page per
//! offering (/projects/ipo/<corp_code>/), from OpenDART registration filings.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::util::today_kst;

type Row =
    (String, String, String, NaiveDate, NaiveDate, Option<NaiveDate>, Option<NaiveDate>, Option<NaiveDate>, String, String, DateTime<Utc>);

/// Static query text: the IPO columns as `Row`, then the rest of the query.
macro_rules! select_ipo {
    ($rest:literal) => {
        concat!(
            "SELECT receipt_no, corp_code, company_name, subscription_start, subscription_end, payment_date,
             announcement_date, allotment_date, corp_cls, details::text, updated_at FROM projects_ipoevent ",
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

fn view(row: &Row, today: NaiveDate) -> Value {
    let (receipt_no, corp_code, name, start, end, payment, announcement, allotment, _cls, details, updated) = row;
    let details: Value = serde_json::from_str(details).unwrap_or_else(|_| json!({}));
    let (state, state_label, days) = status(*start, *end, today);
    let securities = pretty_rows(&details["securities"], &["count", "face_value", "price", "total"]);
    let price_text = details["securities"].get(0).and_then(|s| s["price"].as_str()).unwrap_or("").to_string();
    json!({
        "receipt_no": receipt_no,
        "corp_code": corp_code,
        "name": name,
        "url": crate::routes::reverse("ipo_detail", &[corp_code.clone()]).unwrap_or_default(),
        "dart_url": format!("https://dart.fss.or.kr/dsaf001/main.do?rcpNo={receipt_no}"),
        "start": start.to_string(),
        "end": end.to_string(),
        "payment": payment.map(|d| d.to_string()),
        "announcement": announcement.map(|d| d.to_string()),
        "allotment": allotment.map(|d| d.to_string()),
        "state": state,
        "state_label": state_label,
        "days": days,
        "market": market(&row.8),
        "price": securities.first().and_then(|s| s["price"].as_str()).unwrap_or("").to_string(),
        "price_value": number(&price_text),
        // Margin for 10 shares at the usual 50% rate (FAQ example).
        "margin_10": number(&price_text).map(|p| crate::fx::fmt_num(p * 10.0 * 0.5, 0)),
        "securities": securities,
        "underwriters": pretty_rows(&details["underwriters"], &["count", "amount"]),
        "lead": details["underwriters"].as_array().and_then(|u| u.first()).and_then(|u| u["name"].as_str()).unwrap_or("").to_string(),
        "fund_usage": pretty_rows(&details["fund_usage"], &["amount"]),
        "sellers": pretty_rows(&details["sellers"], &["before", "sold", "after"]),
        "updated": updated.with_timezone(&*crate::util::KST).format("%Y-%m-%d").to_string(),
    })
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let upcoming: Vec<Row> = sqlx::query_as(select_ipo!("WHERE subscription_end >= $1 ORDER BY subscription_start, company_name"))
        .bind(today)
        .fetch_all(&app.db)
        .await?;
    let past: Vec<Row> = sqlx::query_as(select_ipo!("WHERE subscription_end < $1 ORDER BY subscription_start DESC, company_name LIMIT 40"))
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
        "WHERE corp_code <> $1 AND subscription_end >= $2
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

    #[test]
    fn labels_subscription_status() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(status(d("2026-12-09"), d("2026-12-10"), d("2026-12-06")), ("upcoming", "청약 예정", Some(3)));
        assert_eq!(status(d("2026-12-09"), d("2026-12-10"), d("2026-12-10")).0, "open");
        assert_eq!(status(d("2026-12-09"), d("2026-12-10"), d("2026-12-11")).0, "closed");
    }
}
