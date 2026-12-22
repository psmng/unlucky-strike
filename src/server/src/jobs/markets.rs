//! Market data job: KOSPI/KOSDAQ daily series from Bank of Korea ECOS,
//! crude oil spot prices (EIA) and US policy/Treasury rates (Federal Reserve
//! H.15) from FRED, all public domain, stored as
//! `projects_macroobservation` rows. New series backfill 2 years; later runs
//! refresh the last two weeks. Monthly US indicators (CPI, PCE, jobs; BLS
//! and BEA via FRED, public domain) backfill 10 years and re-read the last
//! 13 months, since each release revises earlier months. The scheduled
//! release dates of those reports go to `projects_econ_release`.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;

use super::macro_data::{parse_ecos, parse_fred};
use super::rates::{Cycle, fetch_start};
use super::{Outage, get_json};

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";
const FRED_API_URL: &str = "https://api.stlouisfed.org/fred/series/observations";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// ECOS (stat, item), daily.
    Ecos(&'static str, &'static str),
    /// FRED series id.
    Fred(&'static str),
}

pub struct MarketSeries {
    /// Stored metric name.
    pub metric: &'static str,
    pub name: &'static str,
    pub source: Source,
    /// Monthly observations (stored on the first of the month).
    pub monthly: bool,
}

const fn ecos(metric: &'static str, name: &'static str, item: &'static str) -> MarketSeries {
    MarketSeries { metric, name, source: Source::Ecos("802Y001", item), monthly: false }
}

const fn fred(metric: &'static str, name: &'static str, id: &'static str) -> MarketSeries {
    MarketSeries { metric, name, source: Source::Fred(id), monthly: false }
}

const fn fred_monthly(metric: &'static str, name: &'static str, id: &'static str) -> MarketSeries {
    MarketSeries { metric, name, source: Source::Fred(id), monthly: true }
}

/// ECOS 802Y001 (주식시장, 일): index closes, trading value and foreign net
/// purchases in 억원. Oil uses the macro dashboard's metric names so both
/// pages share one series.
pub static MARKET_SERIES: &[MarketSeries] = &[
    ecos("mk_kospi", "KOSPI지수", "0001000"),
    ecos("mk_kosdaq", "KOSDAQ지수", "0089000"),
    ecos("mk_kospi_value", "유가증권시장 거래대금", "0088000"),
    ecos("mk_kosdaq_value", "코스닥시장 거래대금", "0091000"),
    ecos("mk_kospi_foreign", "유가증권시장 외국인 순매수", "0030000"),
    ecos("mk_kosdaq_foreign", "코스닥시장 외국인 순매수", "0113000"),
    ecos("mk_kospi_cap", "유가증권시장 시가총액", "0183000"),
    fred("wti_oil", "WTI 원유", "DCOILWTICO"),
    fred("brent_oil", "Brent 원유", "DCOILBRENTEU"),
    // US rates for /projects/us-interest-rates/ (Board of Governors, public domain).
    fred("us_fed_upper", "연방기금금리 목표 상단", "DFEDTARU"),
    fred("us_fed_lower", "연방기금금리 목표 하단", "DFEDTARL"),
    fred("us_effr", "실효 연방기금금리", "DFF"),
    fred("us_t3m", "미국 국채 3개월", "DGS3MO"),
    fred("us_t1y", "미국 국채 1년", "DGS1"),
    fred("us_t2y", "미국 국채 2년", "DGS2"),
    fred("us_t5y", "미국 국채 5년", "DGS5"),
    fred("us_t10y", "미국 국채 10년", "DGS10"),
    fred("us_t30y", "미국 국채 30년", "DGS30"),
    // Dollar indices (Board H.10, public domain) and monthly US indicators
    // for /projects/us-economy/: BLS CPI and jobs, BEA PCE (public domain).
    // CPI year-over-year comes from the unadjusted index, as BLS headlines it.
    fred("us_dollar_broad", "달러지수 (광의)", "DTWEXBGS"),
    fred("us_dollar_afe", "달러지수 (주요 선진국 통화)", "DTWEXAFEGS"),
    fred_monthly("us_cpi", "소비자물가지수 (계절조정)", "CPIAUCSL"),
    fred_monthly("us_cpi_nsa", "소비자물가지수", "CPIAUCNS"),
    fred_monthly("us_core_cpi", "근원 소비자물가지수 (계절조정)", "CPILFESL"),
    fred_monthly("us_core_cpi_nsa", "근원 소비자물가지수", "CPILFENS"),
    fred_monthly("us_pce", "PCE 물가지수", "PCEPI"),
    fred_monthly("us_core_pce", "근원 PCE 물가지수", "PCEPILFE"),
    fred_monthly("us_unrate", "실업률", "UNRATE"),
    fred_monthly("us_payrolls", "비농업 고용 (천 명)", "PAYEMS"),
];

/// FRED release ids of the scheduled US reports shown with the indicators.
pub const RELEASES: &[(&str, u32)] = &[("cpi", 10), ("jobs", 50), ("pce", 54)];
const FRED_RELEASE_DATES_URL: &str = "https://api.stlouisfed.org/fred/release/dates";

/// Start of the fetch window for a monthly FRED series.
pub fn monthly_start(latest: Option<NaiveDate>, today: NaiveDate) -> NaiveDate {
    match latest {
        Some(_) => today - chrono::Duration::days(400),
        None => today - chrono::Duration::days(3660),
    }
}

/// Release dates in a FRED release/dates answer.
pub fn parse_release_dates(payload: &serde_json::Map<String, serde_json::Value>) -> Result<Vec<NaiveDate>, String> {
    let list = payload.get("release_dates").and_then(|v| v.as_array()).ok_or("FRED returned no release dates.")?;
    Ok(list
        .iter()
        .filter_map(|r| r.get("date").and_then(|d| d.as_str()))
        .filter_map(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .collect())
}

/// Store past and scheduled dates of each report (a year back, all ahead).
async fn sync_release_dates(db: &PgPool, http: &reqwest::Client, key: &str, today: NaiveDate) -> anyhow::Result<usize> {
    let mut saved = 0;
    for (release, id) in RELEASES {
        let params = [
            ("release_id", id.to_string()),
            ("api_key", key.to_string()),
            ("file_type", "json".to_string()),
            ("realtime_start", (today - chrono::Duration::days(400)).to_string()),
            ("realtime_end", "9999-12-31".to_string()),
            ("include_release_dates_with_no_data", "true".to_string()),
            ("sort_order", "asc".to_string()),
            ("limit", "1000".to_string()),
        ];
        let payload = get_json(http, FRED_RELEASE_DATES_URL, &params, "FRED").await.map_err(anyhow::Error::msg)?;
        let dates: Vec<NaiveDate> = parse_release_dates(&payload).map_err(anyhow::Error::msg)?;
        if dates.is_empty() {
            continue;
        }
        let mut tx = db.begin().await?;
        // Replace upcoming dates: a rescheduled release must not linger.
        sqlx::query("DELETE FROM projects_econ_release WHERE release = $1 AND release_date >= $2")
            .bind(release)
            .bind(today)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO projects_econ_release (release, release_date, fetched_at) SELECT $1, d, now() FROM UNNEST($2::date[]) AS t(d)
             ON CONFLICT (release, release_date) DO UPDATE SET fetched_at = now()",
        )
        .bind(release)
        .bind(&dates)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        saved += dates.len();
    }
    Ok(saved)
}

pub struct Keys<'a> {
    pub ecos: &'a str,
    pub fred: &'a str,
}

async fn sync_series(
    db: &PgPool,
    http: &reqwest::Client,
    keys: &Keys<'_>,
    series: &MarketSeries,
    today: NaiveDate,
) -> anyhow::Result<usize> {
    let latest: Option<(NaiveDate,)> =
        sqlx::query_as("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 HAVING max(observed_on) IS NOT NULL")
            .bind(series.metric)
            .fetch_optional(db)
            .await?;
    let start =
        if series.monthly { monthly_start(latest.map(|r| r.0), today) } else { fetch_start(latest.map(|r| r.0), today, Cycle::Daily) };
    let points = match series.source {
        Source::Ecos(stat, item) => {
            if keys.ecos.is_empty() {
                anyhow::bail!("ECOS_API_KEY is not configured");
            }
            let url = format!(
                "{ECOS_API_URL}/{}/json/kr/1/1000/{stat}/D/{}/{}/{item}",
                keys.ecos,
                start.format("%Y%m%d"),
                today.format("%Y%m%d")
            );
            parse_ecos(&get_json(http, &url, &[], "ECOS").await.map_err(anyhow::Error::msg)?).map_err(anyhow::Error::msg)?
        }
        Source::Fred(id) => {
            if keys.fred.is_empty() {
                anyhow::bail!("FRED_API_KEY is not configured");
            }
            let params = [
                ("series_id", id.to_string()),
                ("api_key", keys.fred.to_string()),
                ("file_type", "json".to_string()),
                ("observation_start", start.to_string()),
                ("observation_end", today.to_string()),
                ("sort_order", "asc".to_string()),
                ("limit", "1000".to_string()),
            ];
            parse_fred(&get_json(http, FRED_API_URL, &params, "FRED").await.map_err(anyhow::Error::msg)?).map_err(anyhow::Error::msg)?
        }
    };
    if points.is_empty() {
        return Ok(0);
    }
    let dates: Vec<NaiveDate> = points.iter().map(|p| p.observed_on).collect();
    let values: Vec<Decimal> = points.iter().map(|p| p.value).collect();
    sqlx::query(
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT $1, d, v, now() FROM UNNEST($2::date[], $3::numeric[]) AS t(d, v)
         ON CONFLICT (metric, observed_on) DO UPDATE SET value = EXCLUDED.value, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(series.metric)
    .bind(&dates)
    .bind(&values)
    .execute(db)
    .await?;
    Ok(points.len())
}

/// sync_market_data. Saves what succeeds and fails at the end if any series
/// failed, so the scheduler retries.
pub async fn sync(db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>) -> anyhow::Result<()> {
    let today = crate::util::today_kst();
    let mut saved = 0;
    let mut failures = Vec::new();
    // One per source, so FRED series still run while ECOS is down.
    let (mut ecos, mut fred) = (Outage::default(), Outage::default());
    for series in MARKET_SERIES {
        let (outage, source) = match series.source {
            Source::Ecos(..) => (&mut ecos, "ECOS"),
            Source::Fred(_) => (&mut fred, "FRED"),
        };
        if outage.is_down() {
            continue;
        }
        match sync_series(db, http, keys, series, today).await {
            Ok(n) => {
                outage.note(None);
                saved += n;
            }
            Err(e) => {
                outage.note(Some(&e.to_string()));
                failures.push(format!("{}: {e}", series.metric));
            }
        }
        if outage.is_down() {
            failures.push(format!("{source} is down; its other series were not tried"));
        }
    }
    println!("Saved {saved} market observation(s); {} problem(s).", failures.len());
    if !keys.fred.is_empty() && !fred.is_down() {
        match sync_release_dates(db, http, keys.fred, today).await {
            Ok(n) => println!("Saved {n} US release date(s)."),
            Err(e) => failures.push(format!("release dates: {e}")),
        }
    }
    if !failures.is_empty() {
        anyhow::bail!("Market data sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_dates() {
        let payload = serde_json::json!({"release_dates": [{"release_id": 10, "date": "2026-12-10"}, {"release_id": 10, "date": "2027-01-13"}, {"date": "x"}]});
        let dates = parse_release_dates(payload.as_object().unwrap()).unwrap();
        assert_eq!(dates, vec![NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(), NaiveDate::from_ymd_opt(2027, 1, 13).unwrap()]);
        assert!(parse_release_dates(serde_json::json!({}).as_object().unwrap()).is_err());
        let today = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        assert_eq!(monthly_start(None, today), NaiveDate::from_ymd_opt(2016, 12, 3).unwrap());
        assert_eq!(monthly_start(Some(today), today), NaiveDate::from_ymd_opt(2025, 11, 6).unwrap());
    }

    #[test]
    fn series_are_unique() {
        for (i, a) in MARKET_SERIES.iter().enumerate() {
            assert!(MARKET_SERIES[i + 1..].iter().all(|b| b.metric != a.metric && b.source != a.source), "{}", a.metric);
            assert!(a.metric.len() <= 32);
        }
    }
}
