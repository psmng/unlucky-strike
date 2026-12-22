//! Exchange rate job: daily KRW rates for every currency in `fx::CURRENCIES`
//! from Bank of Korea ECOS (table 731Y001), stored as `fx_<slug>` observations.
//! The first run backfills two years; later runs fetch the last two weeks.

use chrono::{Duration, NaiveDate};
use rust_decimal::Decimal;
use sqlx::PgPool;

use super::macro_data::parse_ecos;
use super::{Outage, get_json};
use crate::fx::{CURRENCIES, Currency, ECOS_STAT};

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";
const BACKFILL_DAYS: i64 = 730;
const REFRESH_DAYS: i64 = 14;

/// First day to request: two years back for a new currency, else a short
/// overlap with what is stored (ECOS sometimes revises recent values).
pub fn fetch_start(latest: Option<NaiveDate>, today: NaiveDate) -> NaiveDate {
    match latest {
        Some(d) if d > today - Duration::days(BACKFILL_DAYS) => d.min(today) - Duration::days(REFRESH_DAYS),
        _ => today - Duration::days(BACKFILL_DAYS),
    }
}

async fn sync_currency(db: &PgPool, http: &reqwest::Client, key: &str, cur: &Currency, today: NaiveDate) -> anyhow::Result<usize> {
    let latest: Option<(NaiveDate,)> =
        sqlx::query_as("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 HAVING max(observed_on) IS NOT NULL")
            .bind(cur.metric())
            .fetch_optional(db)
            .await?;
    let start = fetch_start(latest.map(|r| r.0), today);
    let url = format!(
        "{ECOS_API_URL}/{key}/json/kr/1/1000/{ECOS_STAT}/D/{}/{}/{}",
        start.format("%Y%m%d"),
        today.format("%Y%m%d"),
        cur.ecos_item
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
    .bind(cur.metric())
    .bind(&dates)
    .bind(&values)
    .execute(db)
    .await?;
    Ok(points.len())
}

/// sync_exchange_rates. Saves what succeeds and fails at the end if any
/// currency failed, so the scheduler retries.
pub async fn sync(db: &PgPool, http: &reqwest::Client, ecos_key: &str) -> anyhow::Result<()> {
    if ecos_key.is_empty() {
        anyhow::bail!("Missing required environment variable: ECOS_API_KEY");
    }
    let today = crate::util::today_kst();
    let mut saved = 0;
    let mut failures = Vec::new();
    let mut outage = Outage::default();
    for cur in CURRENCIES {
        match sync_currency(db, http, ecos_key, cur, today).await {
            Ok(n) => {
                outage.note(None);
                saved += n;
            }
            Err(e) => {
                outage.note(Some(&e.to_string()));
                failures.push(format!("{}: {e}", cur.code));
            }
        }
        if outage.is_down() {
            failures.push("ECOS is down; the rest was not tried".into());
            break;
        }
    }
    println!("Saved {saved} exchange rate observation(s); {} problem(s).", failures.len());
    if !failures.is_empty() {
        anyhow::bail!("Exchange rate sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backfills_new_currencies_and_refreshes_recent_ones() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        assert_eq!(fetch_start(None, today), today - Duration::days(730));
        assert_eq!(fetch_start(Some(today - Duration::days(2)), today), today - Duration::days(16));
        assert_eq!(fetch_start(Some(today - Duration::days(800)), today), today - Duration::days(730));
    }
}
