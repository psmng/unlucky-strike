//! 금 시세 job: daily prices of the 1kg gold bar (순도 99.99%) on the KRX gold
//! market, in won per gram, from 금융위원회_일반상품시세정보 on 공공데이터포털
//! (data.go.kr 15094805, 공공누리 제1유형: source notice required), stored as
//! `projects_macroobservation` rows.
//!
//! The portal publishes a day's prices after 13:00 KST on the next business
//! day. The first run backfills two years, later runs re-read the last two
//! weeks.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;

use super::applyhome::{parse_day, text};
use super::market_funds::{Point, rows, save};
use super::rates::{Cycle, fetch_start};
use super::{RETRY, request_text};

const URL: &str = "https://apis.data.go.kr/1160100/GetGeneralProductInfoService_V3/getGoldPriceInfo_V3";
const SOURCE: &str = "금 시세";
/// 금 99.99_1kg. The name is spelled in several ways, the code is not.
const BAR_1KG: &str = "04020000";
/// Two years of business days, with room for the other bars in case the
/// portal ignores the code filter.
const PAGE: usize = 3000;

/// Metric and response field: won per gram, and grams traded.
const FIELDS: &[(&str, &str)] = &[("gk_close", "clpr"), ("gk_high", "hipr"), ("gk_low", "lopr"), ("gk_volume", "trqu")];

/// Prices of the 1kg bar in an answer. A blank or zero field is skipped (no
/// trade that day), but rows without any closing price are an error.
pub fn parse(body: &str) -> Result<Vec<Point>, String> {
    let rows = rows(body, SOURCE)?;
    let mut points = Vec::new();
    for row in rows.iter().filter(|r| text(r, "srtnCd") == BAR_1KG) {
        let Some(observed_on) = parse_day(&text(row, "basDt")) else { continue };
        for (metric, field) in FIELDS {
            let Ok(value) = text(row, field).replace(',', "").parse::<Decimal>() else { continue };
            if value > Decimal::ZERO {
                points.push(Point { metric, observed_on, value });
            }
        }
    }
    if !rows.is_empty() && !points.iter().any(|p| p.metric == FIELDS[0].0) {
        return Err(format!("{SOURCE} rows have no closing price for {BAR_1KG}."));
    }
    Ok(points)
}

/// sync_gold_price.
pub async fn sync(db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    sync_from(URL, db, http, key).await
}

/// [`sync`] against another server (tests).
pub async fn sync_from(url: &str, db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    if key.is_empty() {
        anyhow::bail!("DATA_GO_KR_API_KEY is not configured");
    }
    let latest: Option<NaiveDate> = sqlx::query_scalar("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1")
        .bind(FIELDS[0].0)
        .fetch_one(db)
        .await?;
    let params = [
        ("serviceKey", key.to_string()),
        ("resultType", "json".to_string()),
        ("pageNo", "1".to_string()),
        ("numOfRows", PAGE.to_string()),
        ("beginBasDt", fetch_start(latest, crate::util::today_kst(), Cycle::Daily).format("%Y%m%d").to_string()),
        ("srtnCd", BAR_1KG.to_string()),
    ];
    let body = request_text(|| http.get(url).query(&params), SOURCE, RETRY).await.map_err(anyhow::Error::msg)?;
    let points = parse(&body).map_err(anyhow::Error::msg)?;
    save(db, &points).await?;
    println!("Gold price: saved {} observation(s).", points.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(items: &str, total: usize) -> String {
        format!(r#"{{"response":{{"header":{{"resultCode":"00"}},"body":{{"totalCount":{total},"items":{items}}}}}}}"#)
    }

    #[test]
    fn reads_the_1kg_bar_only() {
        // The sample row of the official guide, and the 100g bar.
        let body = answer(
            r#"{"item":[
                {"basDt":"20260807","srtnCd":"04020000","isinCd":"KRD040200002","itmsNm":"금 99.99_1kg","clpr":"195540","vs":"1180",
                 "fltRt":".61","mkp":"194500","hipr":"195800","lopr":"193200","trqu":"103290","trPrc":"20119265990"},
                {"basDt":"20260807","srtnCd":"04020100","itmsNm":"미니금 99.99_100g","clpr":"197000","hipr":"0","lopr":"0","trqu":"0"}]}"#,
            2,
        );
        let day = NaiveDate::from_ymd_opt(2026, 8, 7).unwrap();
        let point = |metric, value: i64| Point { metric, observed_on: day, value: value.into() };
        assert_eq!(
            parse(&body).unwrap(),
            [point("gk_close", 195_540), point("gk_high", 195_800), point("gk_low", 193_200), point("gk_volume", 103_290)]
        );
    }

    #[test]
    fn days_without_trades_and_bad_answers() {
        let quiet = r#"{"item":{"basDt":"20260807","srtnCd":"04020000","clpr":"195540","hipr":"0","lopr":"","trqu":"0"}}"#;
        assert_eq!(parse(&answer(quiet, 1)).unwrap().len(), 1, "a day without trades keeps its closing price");
        assert!(parse(&answer(r#""""#, 0)).unwrap().is_empty());
        assert_eq!(parse(&answer(quiet, 2)).unwrap_err(), "금 시세 answered 1 of 2 rows.");
        let renamed = r#"{"item":{"basDt":"20260807","srtnCd":"04020000","close":"195540"}}"#;
        assert!(parse(&answer(renamed, 1)).unwrap_err().contains("no closing price"));
        assert!(parse("Forbidden").unwrap_err().contains("no JSON"));
    }
}
