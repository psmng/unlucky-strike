//! 증시 자금 동향 job: daily investor deposits (투자자예탁금) and credit
//! balances (신용거래융자, 신용거래대주, 예탁증권담보융자) from
//! 금융위원회_금융투자협회종합통계정보 on 공공데이터포털 (data.go.kr
//! 15094809, 이용허락범위 제한 없음), stored in 억원 as
//! `projects_macroobservation` rows.
//!
//! The portal publishes a day's figures after 13:00 KST on the next
//! business day. The first run backfills two years, later runs re-read the
//! last two weeks.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::applyhome::{parse_day, text};
use super::rates::{Cycle, fetch_start};
use super::{RETRY, request_text};

const BASE: &str = "https://apis.data.go.kr/1160100/service/GetKofiaStatisticsInfoService";
/// Two years of business days fit on one page.
const PAGE: usize = 1000;
const SOURCE: &str = "금융투자협회 통계";

/// One stored series: metric, response field (amounts in won).
type Field = (&'static str, &'static str);

/// Operations and the fields read from each. The first field of an operation
/// must be there; the others are skipped when the answer lacks them.
const OPERATIONS: &[(&str, &[Field])] = &[
    ("getSecuritiesMarketTotalCapitalInfo", &[("mf_deposit", "invrDpsgAmt")]),
    (
        "getGrantingOfCreditBalanceInfo",
        &[("mf_margin_loan", "crdTrFingWhl"), ("mf_stock_loan", "crdTrLndrWhl"), ("mf_securities_loan", "dpsgScrtMogFing")],
    ),
];

#[derive(Debug, PartialEq)]
pub struct Point {
    pub metric: &'static str,
    pub observed_on: NaiveDate,
    /// 억원 here; other jobs store their own unit.
    pub value: Decimal,
}

/// Rows of an answer of a 금융위원회 API (`source` names it in errors). The
/// portal sends `items: ""` when there are none, one object instead of a list
/// for a single row, and XML for key errors.
pub(super) fn rows(body: &str, source: &str) -> Result<Vec<Value>, String> {
    let Ok(payload) = serde_json::from_str::<Value>(body) else {
        let reason = ["returnAuthMsg", "resultMsg", "errMsg"].iter().find_map(|t| super::apt_trade::tag(body, t)).unwrap_or_default();
        let safe: String = reason.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ')).take(60).collect();
        return Err(format!("{source} returned no JSON ({}).", if safe.is_empty() { "unknown error" } else { &safe }));
    };
    let response = &payload["response"];
    let code = text(&response["header"], "resultCode");
    if code != "00" {
        let safe: String = code.chars().filter(char::is_ascii_alphanumeric).take(10).collect();
        return Err(format!("{source} returned status {}.", if safe.is_empty() { "unknown" } else { &safe }));
    }
    let body = &response["body"];
    let list = match &body["items"]["item"] {
        Value::Array(list) => list.clone(),
        row @ Value::Object(_) => vec![row.clone()],
        _ => Vec::new(),
    };
    let total: usize = text(body, "totalCount").parse().map_err(|_| format!("{source} returned no totalCount."))?;
    if list.len() < total {
        return Err(format!("{source} answered {} of {total} rows.", list.len()));
    }
    Ok(list)
}

/// Observations in an answer. A blank or zero amount is "not published", not
/// a balance of zero.
pub fn parse(body: &str, fields: &[Field]) -> Result<Vec<Point>, String> {
    let rows = rows(body, SOURCE)?;
    let mut points = Vec::new();
    for row in &rows {
        let Some(observed_on) = parse_day(&text(row, "basDt")) else { continue };
        for (metric, field) in fields {
            let Ok(won) = text(row, field).replace(',', "").parse::<Decimal>() else { continue };
            if won > Decimal::ZERO {
                points.push(Point { metric, observed_on, value: (won / Decimal::from(100_000_000)).round_dp(2) });
            }
        }
    }
    if !rows.is_empty() && !points.iter().any(|p| p.metric == fields[0].0) {
        return Err(format!("{SOURCE} rows have no {} amount.", fields[0].1));
    }
    Ok(points)
}

/// Inserts or updates observations.
pub(super) async fn save(db: &PgPool, points: &[Point]) -> anyhow::Result<()> {
    let metrics: Vec<&str> = points.iter().map(|p| p.metric).collect();
    let dates: Vec<NaiveDate> = points.iter().map(|p| p.observed_on).collect();
    let values: Vec<Decimal> = points.iter().map(|p| p.value).collect();
    // DISTINCT ON: a date listed twice must not fail the whole statement.
    sqlx::query(
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT DISTINCT ON (m, d) m, d, v, now() FROM UNNEST($1::text[], $2::date[], $3::numeric[]) AS t(m, d, v)
         ON CONFLICT (metric, observed_on) DO UPDATE SET value = EXCLUDED.value, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(&metrics)
    .bind(&dates)
    .bind(&values)
    .execute(db)
    .await?;
    Ok(())
}

/// sync_market_funds.
pub async fn sync(db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    sync_from(BASE, db, http, key).await
}

/// [`sync`] against another server (tests). Saves the operations that
/// succeed and fails at the end if any did not, so the scheduler retries.
pub async fn sync_from(base: &str, db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    if key.is_empty() {
        anyhow::bail!("DATA_GO_KR_API_KEY is not configured");
    }
    let today = crate::util::today_kst();
    let mut failures = Vec::new();
    for (operation, fields) in OPERATIONS {
        let latest: Option<NaiveDate> = sqlx::query_scalar("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1")
            .bind(fields[0].0)
            .fetch_one(db)
            .await?;
        let params = [
            ("serviceKey", key.to_string()),
            ("resultType", "json".to_string()),
            ("pageNo", "1".to_string()),
            ("numOfRows", PAGE.to_string()),
            ("beginBasDt", fetch_start(latest, today, Cycle::Daily).format("%Y%m%d").to_string()),
        ];
        let url = format!("{base}/{operation}");
        let answer = request_text(|| http.get(&url).query(&params), SOURCE, RETRY).await;
        match answer.and_then(|body| parse(&body, fields)) {
            Ok(points) => {
                save(db, &points).await?;
                println!("{operation}: saved {} observation(s).", points.len());
            }
            Err(e) => failures.push(format!("{operation}: {e}")),
        }
    }
    if !failures.is_empty() {
        anyhow::bail!("Market fund sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREDIT: &[Field] = OPERATIONS[1].1;

    fn answer(items: &str, total: usize) -> String {
        format!(
            r#"{{"response":{{"header":{{"resultCode":"00","resultMsg":"NORMAL SERVICE."}},"body":{{"numOfRows":1000,"pageNo":1,"totalCount":{total},"items":{items}}}}}}}"#
        )
    }

    #[test]
    fn reads_won_amounts_as_eok() {
        let body = answer(
            r#"{"item":[{"basDt":"20261218","crdTrFingWhl":"27123456789012","crdTrLndrWhl":"5012345678","dpsgScrtMogFing":24000000000000},
                        {"basDt":"20261217","crdTrFingWhl":"27000000000000","crdTrLndrWhl":"","dpsgScrtMogFing":"0"}]}"#,
            2,
        );
        let points = parse(&body, CREDIT).unwrap();
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let point = |metric, d, v: &str| Point { metric, observed_on: day(d), value: v.parse().unwrap() };
        assert_eq!(
            points,
            [
                point("mf_margin_loan", 18, "271234.57"),
                point("mf_stock_loan", 18, "50.12"),
                point("mf_securities_loan", 18, "240000"),
                point("mf_margin_loan", 17, "270000"),
            ]
        );
    }

    #[test]
    fn single_row_and_empty_answers() {
        let one = answer(r#"{"item":{"basDt":"20261218","invrDpsgAmt":"85000000000000"}}"#, 1);
        assert_eq!(parse(&one, OPERATIONS[0].1).unwrap().len(), 1);
        assert!(parse(&answer(r#""""#, 0), OPERATIONS[0].1).unwrap().is_empty());
    }

    #[test]
    fn refuses_errors_and_cut_off_answers() {
        let row = r#"{"item":[{"basDt":"20261218","invrDpsgAmt":"85000000000000"}]}"#;
        assert_eq!(parse(&answer(row, 3), OPERATIONS[0].1).unwrap_err(), "금융투자협회 통계 answered 1 of 3 rows.");
        assert!(parse(&answer(row, 1), CREDIT).unwrap_err().contains("no crdTrFingWhl"), "a renamed field is an error, not an empty day");
        let xml = "<OpenAPI_ServiceResponse><cmmMsgHeader><returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg></cmmMsgHeader></OpenAPI_ServiceResponse>";
        assert!(parse(xml, CREDIT).unwrap_err().contains("SERVICE_KEY_IS_NOT_REGISTERED_ERROR"));
        assert!(parse(r#"{"response":{"header":{"resultCode":"22"}}}"#, CREDIT).unwrap_err().contains("status 22"));
    }
}
