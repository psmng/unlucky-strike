//! Recent OpenDART disclosures for the finance dashboard (live, cached 10 min).

use chrono::NaiveDate;
use serde::Serialize;

const DART_API_URL: &str = "https://opendart.fss.or.kr/api/list.json";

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

#[derive(Serialize, Clone, Debug)]
pub struct Disclosure {
    pub company_name: String,
    pub report_name: String,
    pub receipt_date: String,
    /// 유가, 코스닥, 코넥스 or 기타 (OpenDART corp_cls).
    pub market: String,
    pub url: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct DartFeed {
    pub disclosures: Vec<Disclosure>,
    pub retrieved_at: String,
}

pub async fn recent_disclosures(http: &reqwest::Client, api_key: &str, today: NaiveDate) -> Result<DartFeed, DartError> {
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
        ("page_count", "20".to_string()),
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

pub fn parse_disclosures(payload: &serde_json::Value) -> Result<DartFeed, DartError> {
    let obj = payload.as_object().ok_or_else(|| DartError::new("OpenDART returned an unexpected response."))?;
    let status = obj.get("status").and_then(|s| s.as_str());
    let disclosures = match status {
        Some("013") => Vec::new(),
        Some("000") => {
            let list = obj
                .get("list")
                .and_then(|l| l.as_array())
                .ok_or_else(|| DartError::new("OpenDART returned an unexpected disclosure list."))?;
            list.iter().map(format_disclosure).collect::<Result<Vec<_>, _>>()?
        }
        other => {
            let code = other.filter(|s| s.len() == 3 && s.chars().all(|c| c.is_ascii_digit())).map(String::from);
            return Err(DartError { message: "OpenDART rejected the disclosure request.".into(), status_code: code });
        }
    };
    let now = chrono::Utc::now().with_timezone(&*crate::util::KST);
    Ok(DartFeed { disclosures, retrieved_at: now.format("%Y-%m-%d %H:%M:%S").to_string() })
}

fn format_disclosure(item: &serde_json::Value) -> Result<Disclosure, DartError> {
    let get = |k: &str| item.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let (receipt_no, receipt_date, company, report) = (get("rcept_no"), get("rcept_dt"), get("corp_name"), get("report_nm"));
    let digits = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_digit());
    if !item.is_object() || !digits(receipt_no, 14) || !digits(receipt_date, 8) || company.trim().is_empty() || report.trim().is_empty() {
        return Err(DartError::new("OpenDART returned incomplete disclosure fields."));
    }
    let date =
        NaiveDate::parse_from_str(receipt_date, "%Y%m%d").map_err(|_| DartError::new("OpenDART returned an invalid receipt date."))?;
    Ok(Disclosure {
        company_name: company.trim().to_string(),
        report_name: report.trim().to_string(),
        receipt_date: date.format("%Y-%m-%d").to_string(),
        market: match get("corp_cls") {
            "Y" => "유가",
            "K" => "코스닥",
            "N" => "코넥스",
            _ => "기타",
        }
        .to_string(),
        url: format!("https://dart.fss.or.kr/dsaf001/main.do?rcpNo={receipt_no}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_records_and_errors() {
        let feed = parse_disclosures(&json!({"status": "000", "list": [
            {"rcept_no": "20261205000123", "rcept_dt": "20261205", "corp_name": " 삼성전자 ", "report_nm": "주요사항보고서", "corp_cls": "Y"}
        ]}))
        .unwrap();
        assert_eq!(feed.disclosures[0].company_name, "삼성전자");
        assert_eq!(feed.disclosures[0].receipt_date, "2026-12-05");
        assert_eq!(feed.disclosures[0].market, "유가");
        assert!(parse_disclosures(&json!({"status": "013"})).unwrap().disclosures.is_empty());
        let err = parse_disclosures(&json!({"status": "020"})).unwrap_err();
        assert_eq!(err.status_code.as_deref(), Some("020"));
        assert!(parse_disclosures(&json!({"status": "000", "list": [{"rcept_no": "1"}]})).is_err());
    }
}
