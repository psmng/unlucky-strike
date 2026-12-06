//! Recent OpenDART disclosures for the finance dashboard. The scheduler
//! stores them in `projects_disclosure` (sync_disclosures); pages read only
//! the table.

use chrono::NaiveDate;
use serde::Serialize;
use sqlx::PgPool;

const DART_API_URL: &str = "https://opendart.fss.or.kr/api/list.json";
/// Days of disclosures kept in the table.
const KEEP_DAYS: i64 = 30;

#[derive(Debug)]
pub struct DartError {
    pub message: String,
    pub status_code: Option<String>,
}

impl DartError {
    fn new(message: &str) -> Self {
        DartError { message: message.into(), status_code: None }
    }
}

impl std::fmt::Display for DartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.status_code {
            Some(code) => write!(f, "{} (status {code})", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// One disclosure as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub receipt_no: String,
    pub corp_code: String,
    pub corp_cls: String,
    pub company_name: String,
    pub report_name: String,
    pub receipt_date: NaiveDate,
}

/// A disclosure as the dashboard shows it.
#[derive(Serialize, Clone, Debug)]
pub struct Disclosure {
    pub company_name: String,
    pub report_name: String,
    pub receipt_date: String,
    /// 유가, 코스닥, 코넥스 or 기타 (OpenDART corp_cls).
    pub market: String,
    pub url: String,
}

pub fn market_label(corp_cls: &str) -> &'static str {
    match corp_cls {
        "Y" => "유가",
        "K" => "코스닥",
        "N" => "코넥스",
        _ => "기타",
    }
}

impl Record {
    pub fn view(&self) -> Disclosure {
        Disclosure {
            company_name: self.company_name.clone(),
            report_name: self.report_name.clone(),
            receipt_date: self.receipt_date.to_string(),
            market: market_label(&self.corp_cls).to_string(),
            url: format!("https://dart.fss.or.kr/dsaf001/main.do?rcpNo={}", self.receipt_no),
        }
    }
}

pub async fn fetch(http: &reqwest::Client, api_key: &str, today: NaiveDate) -> Result<Vec<Record>, DartError> {
    if api_key.is_empty() {
        return Err(DartError::new("DART_API_KEY is not configured."));
    }
    let params = [
        ("crtfc_key", api_key.to_string()),
        ("bgn_de", (today - chrono::Duration::days(6)).format("%Y%m%d").to_string()),
        ("end_de", today.format("%Y%m%d").to_string()),
        ("sort", "date".to_string()),
        ("sort_mth", "desc".to_string()),
        ("page_no", "1".to_string()),
        ("page_count", "100".to_string()),
    ];
    let response = http.get(DART_API_URL).query(&params).send().await.map_err(|e| {
        tracing::warn!("OpenDART request error: {}", super::describe_error(e));
        DartError::new("OpenDART could not be reached.")
    })?;
    if !response.status().is_success() {
        tracing::warn!("OpenDART returned HTTP {}", response.status().as_u16());
        return Err(DartError::new("OpenDART could not be reached."));
    }
    let payload: serde_json::Value = response.json().await.map_err(|_| DartError::new("OpenDART returned invalid JSON."))?;
    parse_disclosures(&payload)
}

pub fn parse_disclosures(payload: &serde_json::Value) -> Result<Vec<Record>, DartError> {
    let obj = payload.as_object().ok_or_else(|| DartError::new("OpenDART returned an unexpected response."))?;
    match obj.get("status").and_then(|s| s.as_str()) {
        Some("013") => Ok(Vec::new()),
        Some("000") => {
            let list = obj
                .get("list")
                .and_then(|l| l.as_array())
                .ok_or_else(|| DartError::new("OpenDART returned an unexpected disclosure list."))?;
            // Skip malformed rows instead of dropping the whole batch.
            Ok(list.iter().filter_map(format_disclosure).collect())
        }
        other => {
            let code = other.filter(|s| s.len() == 3 && s.chars().all(|c| c.is_ascii_digit())).map(String::from);
            Err(DartError { message: "OpenDART rejected the disclosure request.".into(), status_code: code })
        }
    }
}

fn format_disclosure(item: &serde_json::Value) -> Option<Record> {
    let get = |k: &str| item.get(k).and_then(|v| v.as_str()).unwrap_or("").trim();
    let (receipt_no, receipt_date, company, report) = (get("rcept_no"), get("rcept_dt"), get("corp_name"), get("report_nm"));
    let digits = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_digit());
    if !digits(receipt_no, 14) || !digits(receipt_date, 8) || company.is_empty() || report.is_empty() {
        return None;
    }
    Some(Record {
        receipt_no: receipt_no.to_string(),
        corp_code: get("corp_code").chars().take(8).collect(),
        corp_cls: get("corp_cls").chars().take(1).collect(),
        company_name: company.to_string(),
        report_name: report.to_string(),
        receipt_date: NaiveDate::parse_from_str(receipt_date, "%Y%m%d").ok()?,
    })
}

/// sync_disclosures: the latest 100 disclosures of the past week.
pub async fn sync(db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    let today = crate::util::today_kst();
    let records = fetch(http, api_key, today).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut tx = db.begin().await?;
    for r in &records {
        sqlx::query(
            "INSERT INTO projects_disclosure (receipt_no, corp_code, corp_cls, company_name, report_name, receipt_date, fetched_at)
             VALUES ($1, $2, $3, $4, $5, $6, now())
             ON CONFLICT (receipt_no) DO UPDATE SET corp_code = EXCLUDED.corp_code, corp_cls = EXCLUDED.corp_cls,
                company_name = EXCLUDED.company_name, report_name = EXCLUDED.report_name, fetched_at = EXCLUDED.fetched_at",
        )
        .bind(&r.receipt_no)
        .bind(&r.corp_code)
        .bind(&r.corp_cls)
        .bind(&r.company_name)
        .bind(&r.report_name)
        .bind(r.receipt_date)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM projects_disclosure WHERE receipt_date < $1")
        .bind(today - chrono::Duration::days(KEEP_DAYS))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    println!("Saved {} disclosure(s).", records.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_records_and_errors() {
        let records = parse_disclosures(&json!({"status": "000", "list": [
            {"rcept_no": "20261205000123", "rcept_dt": "20261205", "corp_name": " 삼성전자 ", "report_nm": "주요사항보고서", "corp_cls": "Y", "corp_code": "00126380"},
            {"rcept_no": "1"}
        ]}))
        .unwrap();
        assert_eq!(records.len(), 1);
        let view = records[0].view();
        assert_eq!(view.company_name, "삼성전자");
        assert_eq!(view.receipt_date, "2026-12-05");
        assert_eq!(view.market, "유가");
        assert_eq!(records[0].corp_code, "00126380");
        assert!(parse_disclosures(&json!({"status": "013"})).unwrap().is_empty());
        let err = parse_disclosures(&json!({"status": "020"})).unwrap_err();
        assert_eq!(err.status_code.as_deref(), Some("020"));
    }
}
