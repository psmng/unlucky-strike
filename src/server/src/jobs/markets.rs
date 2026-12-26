//! Market data job: the US feeds (`jobs::us_feeds`): policy rate, Treasury
//! yields, dollar indices, oil, CPI, PCE and jobs. The scheduled dates of the
//! PCE report go to `projects_econ_release`; BLS has no such list to fetch, so
//! CPI and jobs dates are a table (`econ_calendar`). KOSPI and KOSDAQ have a
//! job of their own (`jobs::stock_index`).

use chrono::NaiveDate;
use sqlx::PgPool;

use super::agencies;
use super::us_feeds::{self, MARKET_FEEDS};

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

/// sync_market_data. Saves what succeeds and fails at the end if any series
/// failed, so the scheduler retries.
pub async fn sync(db: &PgPool, http: &reqwest::Client, keys: &us_feeds::Keys<'_>) -> anyhow::Result<()> {
    let today = crate::util::today_kst();
    let mut saved = 0;
    let mut failures = Vec::new();
    // Each from another agency (one request or two), so none waits on another.
    for feed in MARKET_FEEDS {
        match us_feeds::sync_feed(db, http, keys, feed, today).await {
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
