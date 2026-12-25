//! Market data job: KOSPI/KOSDAQ daily series from Bank of Korea ECOS, stored
//! as `projects_macroobservation` rows (new series backfill 2 years, later
//! runs refresh the last two weeks), then the US feeds (`jobs::us_feeds`):
//! policy rate, Treasury yields, dollar indices, oil, CPI, PCE and jobs. The
//! scheduled dates of the PCE report go to `projects_econ_release`; BLS has no
//! such list to fetch, so CPI and jobs dates are a table (`econ_calendar`).

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;

use super::macro_data::parse_ecos;
use super::rates::{Cycle, fetch_start};
use super::us_feeds::{self, MARKET_FEEDS};
use super::{Outage, agencies, get_json};

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";
const ECOS_STOCKS: &str = "802Y001";

pub struct MarketSeries {
    /// Stored metric name.
    pub metric: &'static str,
    pub name: &'static str,
    /// ECOS item code.
    pub item: &'static str,
}

const fn ecos(metric: &'static str, name: &'static str, item: &'static str) -> MarketSeries {
    MarketSeries { metric, name, item }
}

/// ECOS 802Y001 (주식시장, 일): index closes, trading value and foreign net
/// purchases in 억원.
pub static MARKET_SERIES: &[MarketSeries] = &[
    ecos("mk_kospi", "KOSPI지수", "0001000"),
    ecos("mk_kosdaq", "KOSDAQ지수", "0089000"),
    ecos("mk_kospi_value", "유가증권시장 거래대금", "0088000"),
    ecos("mk_kosdaq_value", "코스닥시장 거래대금", "0091000"),
    ecos("mk_kospi_foreign", "유가증권시장 외국인 순매수", "0030000"),
    ecos("mk_kosdaq_foreign", "코스닥시장 외국인 순매수", "0113000"),
    ecos("mk_kospi_cap", "유가증권시장 시가총액", "0183000"),
];

/// Store the PCE report's dates: the last two months and all ahead.
async fn sync_release_dates(db: &PgPool, http: &reqwest::Client, today: NaiveDate) -> anyhow::Result<usize> {
    let from = today - chrono::Duration::days(60);
    let mut dates = agencies::pce_dates(http).await.map_err(anyhow::Error::msg)?;
    dates.retain(|d| *d >= from);
    if dates.is_empty() {
        anyhow::bail!("BEA lists no PCE report from {from} on");
    }
    // Replaced as a whole: a rescheduled release must not linger.
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM projects_econ_release WHERE release = 'pce'").execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO projects_econ_release (release, release_date, fetched_at) SELECT 'pce', d, now() FROM UNNEST($1::date[]) AS t(d)",
    )
    .bind(&dates)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(dates.len())
}

pub struct Keys<'a> {
    pub ecos: &'a str,
    pub us: us_feeds::Keys<'a>,
}

async fn sync_series(
    db: &PgPool,
    http: &reqwest::Client,
    ecos_key: &str,
    series: &MarketSeries,
    today: NaiveDate,
) -> anyhow::Result<usize> {
    let latest: Option<(NaiveDate,)> =
        sqlx::query_as("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 HAVING max(observed_on) IS NOT NULL")
            .bind(series.metric)
            .fetch_optional(db)
            .await?;
    let start = fetch_start(latest.map(|r| r.0), today, Cycle::Daily);
    if ecos_key.is_empty() {
        anyhow::bail!("ECOS_API_KEY is not configured");
    }
    let url = format!(
        "{ECOS_API_URL}/{ecos_key}/json/kr/1/1000/{ECOS_STOCKS}/D/{}/{}/{}",
        start.format("%Y%m%d"),
        today.format("%Y%m%d"),
        series.item
    );
    let points = parse_ecos(&get_json(http, &url, &[], "ECOS").await.map_err(anyhow::Error::msg)?).map_err(anyhow::Error::msg)?;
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
    let mut ecos = Outage::default();
    for series in MARKET_SERIES {
        if ecos.is_down() {
            failures.push("ECOS is down; its other series were not tried".into());
            break;
        }
        match sync_series(db, http, keys.ecos, series, today).await {
            Ok(n) => {
                ecos.note(None);
                saved += n;
            }
            Err(e) => {
                ecos.note(Some(&e.to_string()));
                failures.push(format!("{}: {e}", series.metric));
            }
        }
    }
    // Each from another agency (one request or two), so none waits on another.
    for feed in MARKET_FEEDS {
        match us_feeds::sync_feed(db, http, &keys.us, feed, today).await {
            Ok(n) => saved += n,
            Err(e) => failures.push(format!("{}: {e}", feed.name())),
        }
    }
    println!("Saved {saved} market observation(s); {} problem(s).", failures.len());
    match sync_release_dates(db, http, today).await {
        Ok(n) => println!("Saved {n} PCE release date(s)."),
        Err(e) => failures.push(format!("release dates: {e}")),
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
    fn series_are_unique() {
        for (i, a) in MARKET_SERIES.iter().enumerate() {
            assert!(MARKET_SERIES[i + 1..].iter().all(|b| b.metric != a.metric && b.item != a.item), "{}", a.metric);
            assert!(a.metric.len() <= 32);
        }
    }
}
