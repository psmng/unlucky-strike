//! Market data job: KOSPI/KOSDAQ daily series from Bank of Korea ECOS,
//! crude oil spot prices (EIA) and US policy/Treasury rates (Federal Reserve
//! H.15) from FRED, all public domain, stored as
//! `projects_macroobservation` rows. New series backfill 2 years; later runs
//! refresh the last two weeks.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;

use super::get_json;
use super::macro_data::{parse_ecos, parse_fred};
use super::rates::{Cycle, fetch_start};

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
}

const fn ecos(metric: &'static str, name: &'static str, item: &'static str) -> MarketSeries {
    MarketSeries { metric, name, source: Source::Ecos("802Y001", item) }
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
    MarketSeries { metric: "wti_oil", name: "WTI 원유", source: Source::Fred("DCOILWTICO") },
    MarketSeries { metric: "brent_oil", name: "Brent 원유", source: Source::Fred("DCOILBRENTEU") },
    // US rates for /projects/us-interest-rates/ (Board of Governors, public domain).
    MarketSeries { metric: "us_fed_upper", name: "연방기금금리 목표 상단", source: Source::Fred("DFEDTARU") },
    MarketSeries { metric: "us_fed_lower", name: "연방기금금리 목표 하단", source: Source::Fred("DFEDTARL") },
    MarketSeries { metric: "us_effr", name: "실효 연방기금금리", source: Source::Fred("DFF") },
    MarketSeries { metric: "us_t3m", name: "미국 국채 3개월", source: Source::Fred("DGS3MO") },
    MarketSeries { metric: "us_t1y", name: "미국 국채 1년", source: Source::Fred("DGS1") },
    MarketSeries { metric: "us_t2y", name: "미국 국채 2년", source: Source::Fred("DGS2") },
    MarketSeries { metric: "us_t5y", name: "미국 국채 5년", source: Source::Fred("DGS5") },
    MarketSeries { metric: "us_t10y", name: "미국 국채 10년", source: Source::Fred("DGS10") },
    MarketSeries { metric: "us_t30y", name: "미국 국채 30년", source: Source::Fred("DGS30") },
];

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
    let start = fetch_start(latest.map(|r| r.0), today, Cycle::Daily);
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
    for series in MARKET_SERIES {
        match sync_series(db, http, keys, series, today).await {
            Ok(n) => saved += n,
            Err(e) => failures.push(format!("{}: {e}", series.metric)),
        }
    }
    println!("Saved {saved} market observation(s) for {} series.", MARKET_SERIES.len() - failures.len());
    if !failures.is_empty() {
        anyhow::bail!("Market data sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_are_unique() {
        for (i, a) in MARKET_SERIES.iter().enumerate() {
            assert!(MARKET_SERIES[i + 1..].iter().all(|b| b.metric != a.metric && b.source != a.source), "{}", a.metric);
            assert!(a.metric.len() <= 32);
        }
    }
}
