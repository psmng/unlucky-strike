//! US series of the finance pages, each from the agency that makes it
//! (`jobs::agencies`), stored as `projects_macroobservation` rows whose
//! `source` names the agency.
//!
//! A series the agency has not filled yet is fetched as far back as the pages
//! need (or as its old FRED rows go), then those old rows are deleted. Later
//! runs refresh the last weeks, or the last 13 months of the monthly reports,
//! since each report revises earlier months.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use sqlx::PgPool;

use super::agencies::{self, EiaRoute, SeriesPoints};
use super::macro_data::Point;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Feed {
    Bls,
    Bea,
    NyFed,
    Treasury,
    Dollar,
    Oil,
    Gas,
}

/// Feeds of sync_market_data. `Oil` and `Gas` also run in sync_macro_data,
/// right before its price alerts.
pub const MARKET_FEEDS: [Feed; 6] = [Feed::Bls, Feed::Bea, Feed::NyFed, Feed::Treasury, Feed::Dollar, Feed::Oil];

pub struct Keys<'a> {
    pub bea: &'a str,
    pub eia: &'a str,
}

/// H.10 comes out on Mondays with the days up to the Friday before, so the
/// newest value is at least this old when the next ones appear.
const DOLLAR_WEEK: i64 = 10;

impl Feed {
    /// Name in error messages.
    pub fn name(self) -> &'static str {
        match self {
            Feed::Bls => "BLS",
            Feed::Bea => "BEA",
            Feed::NyFed => "New York Fed",
            Feed::Treasury => "Treasury",
            Feed::Dollar => "Federal Reserve H.10",
            Feed::Oil => "EIA oil",
            Feed::Gas => "EIA gas",
        }
    }

    /// Stored in `projects_macroobservation.source`.
    pub fn source(self) -> &'static str {
        match self {
            Feed::Bls => "bls",
            Feed::Bea => "bea",
            Feed::NyFed => "nyfed",
            Feed::Treasury => "treasury",
            Feed::Dollar => "frb",
            Feed::Oil | Feed::Gas => "eia",
        }
    }

    /// (stored metric, the agency's series).
    pub fn series(self) -> &'static [(&'static str, &'static str)] {
        match self {
            // CPI year-over-year comes from the unadjusted index, as BLS headlines it.
            Feed::Bls => &[
                ("us_cpi", agencies::CPI),
                ("us_cpi_nsa", agencies::CPI_NSA),
                ("us_core_cpi", agencies::CORE_CPI),
                ("us_core_cpi_nsa", agencies::CORE_CPI_NSA),
                ("us_unrate", agencies::UNRATE),
                ("us_payrolls", agencies::PAYROLLS),
            ],
            Feed::Bea => &[("us_pce", agencies::PCE), ("us_core_pce", agencies::CORE_PCE)],
            Feed::NyFed => {
                &[("us_fed_upper", agencies::TARGET_UPPER), ("us_fed_lower", agencies::TARGET_LOWER), ("us_effr", agencies::EFFR)]
            }
            Feed::Treasury => &[
                ("us_t3m", "BC_3MONTH"),
                ("us_t1y", "BC_1YEAR"),
                ("us_t2y", "BC_2YEAR"),
                ("us_t5y", "BC_5YEAR"),
                ("us_t10y", "BC_10YEAR"),
                ("us_t30y", "BC_30YEAR"),
            ],
            Feed::Dollar => &[("us_dollar_broad", agencies::DOLLAR_BROAD), ("us_dollar_afe", agencies::DOLLAR_AFE)],
            Feed::Oil => &[("wti_oil", agencies::WTI), ("brent_oil", agencies::BRENT)],
            Feed::Gas => &[("henry_hub_gas", agencies::HENRY_HUB)],
        }
    }

    fn monthly(self) -> bool {
        matches!(self, Feed::Bls | Feed::Bea)
    }
}

/// What the table holds of one metric.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    /// Newest row from the agency itself.
    pub latest: Option<NaiveDate>,
    /// Oldest row from anywhere.
    pub first: Option<NaiveDate>,
}

/// Monthly series are kept from here on: ten years, and no later than the rows
/// copied from FRED went back.
const MONTHLY_SINCE: NaiveDate = NaiveDate::from_ymd_opt(2016, 1, 1).unwrap();

/// First day to ask for, or None when the source can't have anything new.
pub fn start(feed: Feed, held: &[Held], today: NaiveDate) -> Option<NaiveDate> {
    if feed.monthly() {
        let complete = held.iter().all(|h| h.latest.is_some() && h.first.is_some_and(|first| first <= MONTHLY_SINCE));
        return Some(if complete { today - Duration::days(400) } else { MONTHLY_SINCE });
    }
    let Some(latest) = held.iter().map(|h| h.latest).min().flatten() else {
        let usual = today - Duration::days(730);
        return Some(held.iter().filter_map(|h| h.first).fold(usual, NaiveDate::min));
    };
    match feed {
        Feed::Dollar if (today - latest).num_days() < DOLLAR_WEEK => None,
        _ => Some(latest - Duration::days(14)),
    }
}

async fn fetch(http: &reqwest::Client, keys: &Keys<'_>, feed: Feed, start: NaiveDate, today: NaiveDate) -> Result<SeriesPoints, String> {
    let ids: Vec<&str> = feed.series().iter().map(|s| s.1).collect();
    match feed {
        Feed::Bls => {
            let mut out = SeriesPoints::new();
            // Ten calendar years at most in one request without a key.
            for from in (start.year()..=today.year()).step_by(10) {
                for (id, points) in agencies::bls(http, &ids, from, (from + 9).min(today.year())).await? {
                    out.entry(id).or_default().extend(points);
                }
            }
            Ok(out)
        }
        Feed::Bea => agencies::bea_pce(http, keys.bea, start.year()..=today.year()).await,
        Feed::NyFed => agencies::ny_fed(http, start, today).await,
        Feed::Treasury => agencies::treasury(http, start, today).await,
        Feed::Dollar => {
            let mut out = SeriesPoints::new();
            for id in ids {
                out.insert(id.to_string(), agencies::dollar_index(http, id, start).await?);
            }
            Ok(out)
        }
        Feed::Oil => agencies::eia(http, keys.eia, EiaRoute::Oil, &ids, false, start, today).await,
        Feed::Gas => agencies::eia(http, keys.eia, EiaRoute::Gas, &ids, false, start, today).await,
    }
}

async fn held(db: &PgPool, feed: Feed) -> anyhow::Result<Vec<Held>> {
    let metrics: Vec<&str> = feed.series().iter().map(|s| s.0).collect();
    let rows: Vec<(String, Option<NaiveDate>, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT metric, max(observed_on) FILTER (WHERE source = $2), min(observed_on)
         FROM projects_macroobservation WHERE metric = ANY($1) GROUP BY metric",
    )
    .bind(&metrics)
    .bind(feed.source())
    .fetch_all(db)
    .await?;
    let by_metric: HashMap<String, Held> = rows.into_iter().map(|(m, latest, first)| (m, Held { latest, first })).collect();
    Ok(metrics.iter().map(|m| by_metric.get(*m).copied().unwrap_or_default()).collect())
}

/// Upsert `points` as `source` rows. `replace`: also delete the metric's rows
/// without a source, copied from FRED; one that an alert was sent for stays
/// (its delivery points at it) unless the agency has the same day.
pub async fn store(db: &PgPool, metric: &str, source: &str, points: &[Point], replace: bool) -> anyhow::Result<()> {
    let dates: Vec<NaiveDate> = points.iter().map(|p| p.observed_on).collect();
    let values: Vec<Decimal> = points.iter().map(|p| p.value).collect();
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at, source)
         SELECT $1, d, v, now(), $4 FROM UNNEST($2::date[], $3::numeric[]) AS t(d, v)
         ON CONFLICT (metric, observed_on) DO UPDATE
         SET value = EXCLUDED.value, fetched_at = EXCLUDED.fetched_at, source = EXCLUDED.source",
    )
    .bind(metric)
    .bind(&dates)
    .bind(&values)
    .bind(source)
    .execute(&mut *tx)
    .await?;
    if replace {
        sqlx::query(
            "DELETE FROM projects_macroobservation o WHERE metric = $1 AND source = ''
             AND NOT EXISTS (SELECT 1 FROM projects_macroalertdelivery a WHERE a.observation_id = o.id)",
        )
        .bind(metric)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Save one feed: number of values. An answer that lacks one of the series is
/// an error, after the others are saved.
pub async fn sync_feed(db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>, feed: Feed, today: NaiveDate) -> anyhow::Result<usize> {
    let held = held(db, feed).await?;
    let Some(start) = start(feed, &held, today) else { return Ok(0) };
    let data = fetch(http, keys, feed, start, today).await.map_err(anyhow::Error::msg)?;
    let (mut saved, mut missing) = (0, Vec::new());
    for ((metric, id), held) in feed.series().iter().zip(&held) {
        match data.get(*id).filter(|points| !points.is_empty()) {
            Some(points) => {
                store(db, metric, feed.source(), points, held.latest.is_none()).await?;
                saved += points.len();
            }
            None => missing.push(*metric),
        }
    }
    if !missing.is_empty() {
        anyhow::bail!("{} returned nothing for {}", feed.name(), missing.join(", "));
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Feed; 7] = [Feed::Bls, Feed::Bea, Feed::NyFed, Feed::Treasury, Feed::Dollar, Feed::Oil, Feed::Gas];

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn metrics_are_unique_and_fit() {
        let mut metrics: Vec<&str> = ALL.iter().flat_map(|f| f.series()).map(|s| s.0).collect();
        assert!(metrics.iter().all(|m| m.len() <= 32) && ALL.iter().all(|f| f.source().len() <= 16));
        let count = metrics.len();
        metrics.sort_unstable();
        metrics.dedup();
        assert_eq!(metrics.len(), count);
    }

    #[test]
    fn replaces_old_rows_then_refreshes() {
        let today = d(2026, 12, 25);
        let old = Held { latest: None, first: Some(d(2024, 6, 3)) };
        let new = |latest| Held { latest: Some(latest), first: Some(d(2024, 6, 3)) };
        // As far back as the old rows, at least two years.
        assert_eq!(start(Feed::Oil, &[old, old], today), Some(d(2024, 6, 3)));
        assert_eq!(start(Feed::Oil, &[Held::default(); 2], today), Some(d(2024, 12, 25)));
        assert_eq!(start(Feed::Oil, &[new(d(2026, 12, 21)), old], today), Some(d(2024, 6, 3)), "one is still old");
        assert_eq!(start(Feed::Bls, &[old], today), Some(MONTHLY_SINCE));
        let short = Held { latest: Some(d(2026, 11, 1)), first: Some(d(2017, 1, 1)) };
        assert_eq!(start(Feed::Bls, &[short], today), Some(MONTHLY_SINCE), "older months are still missing");
        assert_eq!(start(Feed::Treasury, &[new(d(2026, 12, 24))], today), Some(d(2026, 12, 10)));
        let full = Held { latest: Some(d(2026, 11, 1)), first: Some(MONTHLY_SINCE) };
        assert_eq!(start(Feed::Bea, &[full], today), Some(d(2025, 11, 20)));
        // The dollar index page changes once a week.
        assert_eq!(start(Feed::Dollar, &[new(d(2026, 12, 18))], d(2026, 12, 27)), None);
        assert_eq!(start(Feed::Dollar, &[new(d(2026, 12, 18))], d(2026, 12, 28)), Some(d(2026, 12, 4)));
    }
}
