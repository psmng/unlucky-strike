//! Interest rate job: Bank of Korea ECOS series for the rates page, stored as
//! `ir_<key>` observations (monthly series on the first day of the month).
//! New series backfill (2 years daily, 10 years monthly); later runs refresh
//! the recent part. It also collects the monthly foreign portfolio flows
//! ([`FOREIGN_SERIES`]) of the balance of payments.

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::macro_data::{Point, parse_ecos};
use super::{Outage, get_json};

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cycle {
    Daily,
    Monthly,
}

pub struct RateSeries {
    pub key: &'static str,
    pub name: &'static str,
    /// Row group on the page.
    pub group: &'static str,
    pub stat: &'static str,
    pub item: &'static str,
    pub cycle: Cycle,
    /// Years to maturity for the government bond yield curve.
    pub maturity: Option<u32>,
}

const fn s(key: &'static str, name: &'static str, group: &'static str, stat: &'static str, item: &'static str, cycle: Cycle) -> RateSeries {
    RateSeries { key, name, group, stat, item, cycle, maturity: None }
}
const fn bond(key: &'static str, name: &'static str, item: &'static str, years: u32) -> RateSeries {
    RateSeries { key, name, group: "국고채", stat: "817Y002", item, cycle: Cycle::Daily, maturity: Some(years) }
}

/// ECOS 722Y001 (base rate), 817Y002 (market rates, daily), 121Y002 / 121Y006
/// (deposit and loan rates on new business, monthly).
pub static RATE_SERIES: &[RateSeries] = &[
    s("base", "한국은행 기준금리", "기준·단기", "722Y001", "0101000", Cycle::Daily),
    s("call", "콜금리(1일)", "기준·단기", "817Y002", "010101000", Cycle::Daily),
    s("cd91", "CD 91일", "기준·단기", "817Y002", "010502000", Cycle::Daily),
    bond("ktb1", "국고채 1년", "010190000", 1),
    bond("ktb2", "국고채 2년", "010195000", 2),
    bond("ktb3", "국고채 3년", "010200000", 3),
    bond("ktb5", "국고채 5년", "010200001", 5),
    bond("ktb10", "국고채 10년", "010210000", 10),
    bond("ktb20", "국고채 20년", "010220000", 20),
    bond("ktb30", "국고채 30년", "010230000", 30),
    s("corp_aa", "회사채 3년 AA-", "회사채", "817Y002", "010300000", Cycle::Daily),
    s("corp_bbb", "회사채 3년 BBB-", "회사채", "817Y002", "010320000", Cycle::Daily),
    s("deposit", "정기예금", "예금(신규 취급)", "121Y002", "BEABAA211", Cycle::Monthly),
    s("deposit_1y", "정기예금 1~2년", "예금(신규 취급)", "121Y002", "BEABAA2113", Cycle::Monthly),
    s("savings", "저축성 수신 평균", "예금(신규 취급)", "121Y002", "BEABAA2", Cycle::Monthly),
    s("loan", "대출 평균", "대출(신규 취급)", "121Y006", "BECBLA01", Cycle::Monthly),
    s("mortgage", "주택담보대출", "대출(신규 취급)", "121Y006", "BECBLA0302", Cycle::Monthly),
    s("credit", "일반신용대출", "대출(신규 취급)", "121Y006", "BECBLA03051", Cycle::Monthly),
    s("household", "가계대출", "대출(신규 취급)", "121Y006", "BECBLA03", Cycle::Monthly),
];

/// Foreign money into Korean securities: (metric, name, ECOS item) of the
/// Bank of Korea's balance of payments (301Y013, 증권투자 부채), monthly, net,
/// in million US dollars. Out in the second week of the month after next.
pub static FOREIGN_SERIES: &[(&str, &str, &str)] = &[("ff_stocks", "주식", "BOPF22100000"), ("ff_bonds", "채권", "BOPF22200000")];

impl RateSeries {
    pub fn metric(&self) -> String {
        format!("ir_{}", self.key)
    }
}

/// ECOS period text for a date: 20261206 (daily) or 202612 (monthly).
fn period(date: NaiveDate, cycle: Cycle) -> String {
    match cycle {
        Cycle::Daily => date.format("%Y%m%d").to_string(),
        Cycle::Monthly => date.format("%Y%m").to_string(),
    }
}

/// First day to request for a series, given its latest stored date.
pub fn fetch_start(latest: Option<NaiveDate>, today: NaiveDate, cycle: Cycle) -> NaiveDate {
    let (backfill, overlap) = match cycle {
        Cycle::Daily => (Duration::days(730), Duration::days(14)),
        Cycle::Monthly => (Duration::days(3660), Duration::days(100)),
    };
    match latest {
        Some(d) if d > today - backfill => d.min(today) - overlap,
        _ => today - backfill,
    }
}

/// Monthly rows have TIME "202610"; store them on the first of the month.
pub fn normalize_monthly(payload: &mut serde_json::Map<String, Value>) {
    if let Some(rows) = payload.get_mut("StatisticSearch").and_then(|r| r.get_mut("row")).and_then(|r| r.as_array_mut()) {
        for row in rows {
            if let Some(time) = row.get("TIME").and_then(|t| t.as_str()).filter(|t| t.len() == 6).map(|t| format!("{t}01")) {
                row["TIME"] = Value::String(time);
            }
        }
    }
}

async fn sync_series(db: &PgPool, http: &reqwest::Client, key: &str, series: &RateSeries, today: NaiveDate) -> anyhow::Result<usize> {
    let latest: Option<(NaiveDate,)> =
        sqlx::query_as("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 HAVING max(observed_on) IS NOT NULL")
            .bind(series.metric())
            .fetch_optional(db)
            .await?;
    let start = fetch_start(latest.map(|r| r.0), today, series.cycle);
    let cycle = if series.cycle == Cycle::Daily { "D" } else { "M" };
    let url = format!(
        "{ECOS_API_URL}/{key}/json/kr/1/1000/{}/{cycle}/{}/{}/{}",
        series.stat,
        period(start, series.cycle),
        period(today, series.cycle),
        series.item
    );
    let mut payload = get_json(http, &url, &[], "ECOS").await.map_err(anyhow::Error::msg)?;
    if series.cycle == Cycle::Monthly {
        normalize_monthly(&mut payload);
    }
    let points = parse_ecos(&payload).map_err(anyhow::Error::msg)?;
    if points.is_empty() {
        return Ok(0);
    }
    save(db, &series.metric(), &points).await
}

async fn save(db: &PgPool, metric: &str, points: &[Point]) -> anyhow::Result<usize> {
    let dates: Vec<NaiveDate> = points.iter().map(|p| p.observed_on).collect();
    let values: Vec<Decimal> = points.iter().map(|p| p.value).collect();
    sqlx::query(
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT $1, d, v, now() FROM UNNEST($2::date[], $3::numeric[]) AS t(d, v)
         ON CONFLICT (metric, observed_on) DO UPDATE SET value = EXCLUDED.value, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(metric)
    .bind(&dates)
    .bind(&values)
    .execute(db)
    .await?;
    Ok(points.len())
}

/// Save the foreign portfolio flows: number of values. `base` is the ECOS
/// address. The whole period is read each time, as past months are revised.
pub async fn sync_foreign(base: &str, db: &PgPool, http: &reqwest::Client, key: &str, today: NaiveDate) -> anyhow::Result<usize> {
    let cycle = Cycle::Monthly;
    let (start, end) = (period(fetch_start(None, today, cycle), cycle), period(today, cycle));
    let mut saved = 0;
    for (metric, _, item) in FOREIGN_SERIES {
        let url = format!("{base}/{key}/json/kr/1/1000/301Y013/M/{start}/{end}/{item}");
        let mut payload = get_json(http, &url, &[], "ECOS").await.map_err(anyhow::Error::msg)?;
        normalize_monthly(&mut payload);
        let points = parse_ecos(&payload).map_err(anyhow::Error::msg)?;
        if points.is_empty() {
            anyhow::bail!("{metric}: no observations were returned");
        }
        saved += save(db, metric, &points).await?;
    }
    Ok(saved)
}

/// sync_interest_rates. Saves what succeeds and fails at the end if any
/// series failed, so the scheduler retries.
pub async fn sync(db: &PgPool, http: &reqwest::Client, ecos_key: &str) -> anyhow::Result<()> {
    if ecos_key.is_empty() {
        anyhow::bail!("Missing required environment variable: ECOS_API_KEY");
    }
    let today = crate::util::today_kst();
    let mut saved = 0;
    let mut failures = Vec::new();
    let mut outage = Outage::default();
    for series in RATE_SERIES {
        match sync_series(db, http, ecos_key, series, today).await {
            Ok(n) => {
                outage.note(None);
                saved += n;
            }
            Err(e) => {
                outage.note(Some(&e.to_string()));
                failures.push(format!("{}: {e}", series.key));
            }
        }
        if outage.is_down() {
            failures.push("ECOS is down; the rest was not tried".into());
            break;
        }
    }
    if !outage.is_down() {
        match sync_foreign(ECOS_API_URL, db, http, ecos_key, today).await {
            Ok(n) => saved += n,
            Err(e) => failures.push(e.to_string()),
        }
    }
    println!("Saved {saved} interest rate observation(s); {} problem(s).", failures.len());
    if !failures.is_empty() {
        anyhow::bail!("Interest rate sync failed for {}", failures.join("; "));
    }
    Ok(())
}

/// Month label for a monthly observation date: "2026년 10월".
pub fn month_label(date: NaiveDate) -> String {
    format!("{}년 {}월", date.year(), date.month())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn series_are_unique() {
        for (i, a) in RATE_SERIES.iter().enumerate() {
            assert!(RATE_SERIES[i + 1..].iter().all(|b| b.key != a.key && (b.stat, b.item) != (a.stat, a.item)), "{}", a.key);
            assert!(a.metric().len() <= 32);
        }
    }

    #[test]
    fn plans_fetch_windows() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        assert_eq!(fetch_start(None, today, Cycle::Daily), today - Duration::days(730));
        assert_eq!(fetch_start(None, today, Cycle::Monthly), today - Duration::days(3660));
        let last = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        assert_eq!(fetch_start(Some(last), today, Cycle::Monthly), last - Duration::days(100));
        assert_eq!(period(today, Cycle::Monthly), "202612");
    }

    #[test]
    fn reads_monthly_rows() {
        let mut payload = json!({"StatisticSearch": {"row": [{"TIME": "202610", "DATA_VALUE": "2.77"}]}});
        normalize_monthly(payload.as_object_mut().unwrap());
        let points = parse_ecos(payload.as_object().unwrap()).unwrap();
        assert_eq!(points[0].observed_on, NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());
        assert_eq!(month_label(points[0].observed_on), "2026년 10월");
    }
}
