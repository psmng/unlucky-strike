//! KOSPI and KOSDAQ daily closes, trading value and market capitalization
//! from 금융위원회_지수시세정보 on 공공데이터포털 (data.go.kr 15094807,
//! 공공누리 제1유형: source notice required), stored as
//! `projects_macroobservation` rows.
//!
//! The portal publishes a day after 13:00 KST on the next business day and has
//! 2020-01-02 on. The first run takes all of it and then deletes the rows of
//! the source used before; later runs re-read the last two weeks.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;

use super::applyhome::{parse_day, text};
use super::macro_data::Point;
use super::market_funds::rows;
use super::rates::{Cycle, fetch_start};
use super::{RETRY, request_text, us_feeds};

const URL: &str = "https://apis.data.go.kr/1160100/GetMarketIndexInfoService_V3/getStockMarketIndex_V3";
const SOURCE: &str = "지수 시세";
/// `projects_macroobservation.source` of the rows.
pub const FSC: &str = "fsc";
/// First day the portal has.
pub const FIRST: NaiveDate = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
/// Twelve years of business days in one answer.
const PAGE: usize = 3000;
const WON_PER_EOK: i64 = 100_000_000;

pub struct Index {
    /// `idxNm` in the portal.
    pub name: &'static str,
    pub close: &'static str,
    /// 거래대금 and 시가총액, 억원.
    pub value: &'static str,
    pub cap: &'static str,
}

pub static INDEXES: &[Index] = &[
    Index { name: "코스피", close: "mk_kospi", value: "mk_kospi_value", cap: "mk_kospi_cap" },
    Index { name: "코스닥", close: "mk_kosdaq", value: "mk_kosdaq_value", cap: "mk_kosdaq_cap" },
];

/// Every metric this job stores.
pub fn metrics() -> Vec<&'static str> {
    INDEXES.iter().flat_map(|i| [i.close, i.value, i.cap]).collect()
}

/// Series of one index in an answer: (metric, points).
pub fn parse(body: &str, index: &Index) -> Result<Vec<(&'static str, Vec<Point>)>, String> {
    let rows = rows(body, SOURCE)?;
    let series = |metric: &'static str, field: &str, divisor: i64| {
        let points: Vec<Point> = rows
            .iter()
            .filter(|r| text(r, "idxNm").trim() == index.name)
            .filter_map(|r| {
                let value = text(r, field).replace(',', "").parse::<Decimal>().ok().filter(|v| *v > Decimal::ZERO)?;
                Some(Point { observed_on: parse_day(&text(r, "basDt"))?, value: (value / Decimal::from(divisor)).round_dp(2) })
            })
            .collect();
        (metric, points)
    };
    let out =
        vec![series(index.close, "clpr", 1), series(index.value, "trPrc", WON_PER_EOK), series(index.cap, "lstgMrktTotAmt", WON_PER_EOK)];
    if out[0].1.is_empty() {
        return Err(format!("{SOURCE} has no closing price for {}.", index.name));
    }
    Ok(out)
}

/// sync_stock_index.
pub async fn sync(db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    sync_from(URL, db, http, key).await
}

/// [`sync`] against another server (tests).
pub async fn sync_from(url: &str, db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    if key.is_empty() {
        anyhow::bail!("DATA_GO_KR_API_KEY is not configured");
    }
    let today = crate::util::today_kst();
    let mut failures = Vec::new();
    for index in INDEXES {
        let latest: Option<NaiveDate> =
            sqlx::query_scalar("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 AND source = $2")
                .bind(index.close)
                .bind(FSC)
                .fetch_one(db)
                .await?;
        let start = latest.map_or(FIRST, |_| fetch_start(latest, today, Cycle::Daily).max(FIRST));
        let params = [
            ("serviceKey", key.to_string()),
            ("resultType", "json".to_string()),
            ("pageNo", "1".to_string()),
            ("numOfRows", PAGE.to_string()),
            ("beginBasDt", start.format("%Y%m%d").to_string()),
            ("idxNm", index.name.to_string()),
        ];
        let answer = request_text(|| http.get(url).query(&params), SOURCE, RETRY).await;
        match answer.and_then(|body| parse(&body, index)) {
            Ok(series) => {
                for (metric, points) in series {
                    us_feeds::store(db, metric, FSC, &points, latest.is_none()).await?;
                    println!("{metric}: saved {} observation(s).", points.len());
                }
            }
            Err(e) => failures.push(format!("{}: {e}", index.name)),
        }
    }
    if !failures.is_empty() {
        anyhow::bail!("Stock index sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(items: &str, total: usize) -> String {
        format!(r#"{{"response":{{"header":{{"resultCode":"00"}},"body":{{"totalCount":{total},"items":{{"item":[{items}]}}}}}}}}"#)
    }

    #[test]
    fn reads_closes_and_won_amounts_as_eok() {
        let body = answer(
            r#"{"basDt":"20261223","idxNm":"코스피","idxCsf":"KOSPI시리즈","clpr":"4108.62","trPrc":"12345678901234","lstgMrktTotAmt":"3380000000000000"},
               {"basDt":"20261223","idxNm":"코스피 200","clpr":"580.1","trPrc":"1","lstgMrktTotAmt":"1"},
               {"basDt":"20261222","idxNm":"코스피","clpr":"4,100.00","trPrc":"0","lstgMrktTotAmt":""}"#,
            3,
        );
        let got = parse(&body, &INDEXES[0]).unwrap();
        let flat: Vec<(&str, String, String)> = got
            .iter()
            .flat_map(|(m, points)| points.iter().map(|p| (*m, p.observed_on.to_string(), p.value.normalize().to_string())))
            .collect();
        let row = |m, d: &str, v: &str| (m, d.to_string(), v.to_string());
        assert_eq!(
            flat,
            [
                row("mk_kospi", "2026-12-23", "4108.62"),
                row("mk_kospi", "2026-12-22", "4100"),
                row("mk_kospi_value", "2026-12-23", "123456.79"),
                row("mk_kospi_cap", "2026-12-23", "33800000"),
            ]
        );
    }

    #[test]
    fn an_answer_without_the_index_is_an_error() {
        let other = answer(r#"{"basDt":"20261223","idxNm":"KOSPI","clpr":"4108.62"}"#, 1);
        assert_eq!(parse(&other, &INDEXES[0]).unwrap_err(), "지수 시세 has no closing price for 코스피.");
        assert!(parse(&answer("", 0), &INDEXES[1]).is_err(), "two weeks always hold a trading day");
        assert!(parse("Forbidden", &INDEXES[0]).unwrap_err().contains("no JSON"));
    }
}
