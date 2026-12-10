//! The `scheduler` process: runs the daily data jobs at 18:00 UTC
//! (03:00 KST), like the old cron entries, OpenDART disclosures hourly in
//! Korean business hours, and the exchange rate job also at
//! 01:00 and 07:00 UTC (10:00 and 16:00 KST) so rate pages show the day's
//! rate (interest rates and market indices too). GA4 / Search Console
//! analytics for the admin dashboard run with the daily jobs (청약 notices also
//! with the intraday ones), apartment trades at 17:00 UTC (02:00 KST), and new or
//! changed sitemap URLs go to IndexNow at 19:00 UTC (04:00 KST). A failed job is retried every hour until it succeeds.
//! Every run is recorded in `scheduler_job_status`, and the host is sampled
//! every 5 minutes into `server_metric` (see `monitor.rs`, /admin/system/).

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Timelike, Utc};
use tokio::sync::Mutex;

use crate::config::Config;

const RETRY_DELAY: Duration = Duration::from_secs(60 * 60);
const CATCH_UP_DELAY: Duration = Duration::from_secs(2 * 60);

/// UTC hours the scheduler wakes at, and the jobs it runs then. Disclosures
/// run hourly from 07:00 to 20:00 KST (22:00-11:00 UTC).
const DAILY: &[&str] = &[
    "sync_finance_calendar",
    "sync_macro_data",
    "sync_exchange_rates",
    "sync_interest_rates",
    "sync_market_data",
    "sync_financial_products",
    "sync_history_data",
    "sync_analytics",
    "sync_apt_subscriptions",
];
const INTRADAY: &[&str] = &["sync_exchange_rates", "sync_interest_rates", "sync_market_data", "sync_disclosures", "sync_apt_subscriptions"];
/// Apartment trades alone at 02:00 KST: thousands of calls, done before the
/// 03:00 KST daily jobs and the 04:30 KST backup.
const APT_TRADES: &[&str] = &["sync_apt_trades"];
const DISCLOSURES: &[&str] = &["sync_disclosures"];
/// An hour after the daily data jobs, so sitemap lastmod values are fresh.
const INDEXNOW: &[&str] = &["sync_indexnow"];
const SCHEDULE: &[(u32, &[&str])] = &[
    (0, DISCLOSURES),
    (1, INTRADAY),
    (2, DISCLOSURES),
    (3, DISCLOSURES),
    (4, DISCLOSURES),
    (5, DISCLOSURES),
    (6, DISCLOSURES),
    (7, INTRADAY),
    (8, DISCLOSURES),
    (9, DISCLOSURES),
    (10, DISCLOSURES),
    (11, DISCLOSURES),
    (17, APT_TRADES),
    (18, DAILY),
    (19, INDEXNOW),
    (22, DISCLOSURES),
    (23, DISCLOSURES),
];

/// Every job name in the schedule, once.
pub fn all_jobs() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = SCHEDULE.iter().flat_map(|(_, jobs)| jobs.iter().copied()).collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub fn next_run_after(now: DateTime<Utc>) -> DateTime<Utc> {
    let day = now.date_naive();
    SCHEDULE
        .iter()
        .flat_map(|(h, _)| [0, 1].map(|d| (day + chrono::Duration::days(d)).and_hms_opt(*h, 0, 0).unwrap().and_utc()))
        .filter(|t| *t > now)
        .min()
        .expect("schedule is not empty")
}

/// UTC hours at which `job` is scheduled, in order.
pub fn hours_of(job: &str) -> Vec<u32> {
    SCHEDULE.iter().filter(|(_, jobs)| jobs.contains(&job)).map(|(h, _)| *h).collect()
}

/// Longest wait between two scheduled runs of `job`, in hours (24 for a
/// daily job). A job whose last success is older than this (plus some
/// slack) has missed a run.
pub fn longest_gap_hours(job: &str) -> u32 {
    let hours = hours_of(job);
    if hours.is_empty() {
        return 24;
    }
    let mut gaps: Vec<u32> = hours.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.push(24 - hours[hours.len() - 1] + hours[0]);
    gaps.into_iter().max().unwrap_or(24)
}

/// The latest scheduled run of `job` at or before `now`.
pub fn last_due(job: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let day = now.date_naive();
    hours_of(job)
        .into_iter()
        .flat_map(|h| [0, 1].map(|d| (day - chrono::Duration::days(d)).and_hms_opt(h, 0, 0).unwrap().and_utc()))
        .filter(|t| *t <= now)
        .max()
}

/// Jobs whose last scheduled run has not succeeded since it was due, e.g.
/// because a deploy or reboot restarted the scheduler while the run (or its
/// hourly retries) was in progress. Jobs that never ran are left alone.
pub fn missed(now: DateTime<Utc>, last_success: &[(String, Option<DateTime<Utc>>)]) -> Vec<&'static str> {
    all_jobs()
        .into_iter()
        .filter(|job| {
            let Some((_, success)) = last_success.iter().find(|(name, _)| name == job) else { return false };
            match (last_due(job, now), success) {
                (Some(due), Some(at)) => *at < due,
                (Some(_), None) => true,
                (None, _) => false,
            }
        })
        .collect()
}

fn jobs_at(hour: u32) -> &'static [&'static str] {
    SCHEDULE.iter().find(|(h, _)| *h == hour).map(|(_, jobs)| *jobs).unwrap_or(&[])
}

pub async fn run_job(name: &str, db: &sqlx::PgPool, http: &reqwest::Client, config: &Config) -> anyhow::Result<()> {
    match name {
        "sync_finance_calendar" => {
            let n = super::dart_calendar::sync(db, http, &config.dart_api_key).await?;
            println!("Saved {n} upcoming IPO schedule(s).");
            Ok(())
        }
        "sync_exchange_rates" => super::fx::sync(db, http, &config.ecos_api_key).await,
        "sync_interest_rates" => super::rates::sync(db, http, &config.ecos_api_key).await,
        "sync_market_data" => {
            super::markets::sync(db, http, &super::markets::Keys { ecos: &config.ecos_api_key, fred: &config.fred_api_key }).await
        }
        "sync_financial_products" => super::finlife::sync(db, http, &config.finlife_api_key).await,
        "sync_history_data" => super::history::sync(db, http, &config.ecos_api_key, &config.fred_api_key).await,
        "sync_disclosures" => super::dart::sync(db, http, &config.dart_api_key).await,
        "sync_analytics" => super::analytics::sync(db, config, super::analytics::DAILY_DAYS).await,
        "sync_indexnow" => super::indexnow::sync(db, http, config).await,
        "sync_apt_subscriptions" => super::applyhome::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_apt_trades" => super::apt_trade::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_macro_data" => {
            let keys =
                super::macro_data::Keys { ecos: &config.ecos_api_key, fred: &config.fred_api_key, discord: &config.discord_webhook_url };
            super::macro_data::sync(db, http, &keys).await
        }
        other => anyhow::bail!("unknown job {other}"),
    }
}

/// Run until success, waiting an hour between attempts. A job that is
/// still retrying when the next day's run comes around is not started twice.
async fn run_with_retry(name: &'static str, db: sqlx::PgPool, http: reqwest::Client, config: Config, lock: Arc<Mutex<()>>) {
    let Ok(_guard) = lock.try_lock() else {
        println!("{name} is already running; skipping.");
        return;
    };
    loop {
        println!("Running {name}.");
        match super::monitor::run_recorded(name, &db, &http, &config).await {
            Ok(()) => {
                println!("{name} completed successfully.");
                return;
            }
            Err(e) => {
                eprintln!("{name} failed: {e:#}; retrying in {} seconds.", RETRY_DELAY.as_secs());
                tokio::time::sleep(RETRY_DELAY).await;
            }
        }
    }
}

pub async fn run_forever(db: sqlx::PgPool, config: Config) -> anyhow::Result<()> {
    let http = super::http_client();
    tokio::spawn(super::monitor::sample_forever(db.clone(), config.clone()));
    let locks: Vec<(&'static str, Arc<Mutex<()>>)> = all_jobs().into_iter().map(|n| (n, Arc::new(Mutex::new(())))).collect();
    // Catch up on runs missed while the scheduler was down, after a short
    // pause so a deploy can finish restarting the other containers.
    {
        let (db, http, config, locks) = (db.clone(), http.clone(), config.clone(), locks.clone());
        tokio::spawn(async move {
            tokio::time::sleep(CATCH_UP_DELAY).await;
            let rows: Vec<(String, Option<DateTime<Utc>>)> =
                sqlx::query_as("SELECT job, last_success_at FROM scheduler_job_status").fetch_all(&db).await.unwrap_or_default();
            for name in missed(Utc::now(), &rows) {
                println!("Catching up on {name} (missed while the scheduler was down).");
                if let Some((_, lock)) = locks.iter().find(|(n, _)| *n == name) {
                    tokio::spawn(run_with_retry(name, db.clone(), http.clone(), config.clone(), lock.clone()));
                }
            }
        });
    }
    loop {
        let now = Utc::now();
        let next = next_run_after(now);
        println!("Next data sync at {next} ({:?}).", jobs_at(next.hour()));
        tokio::time::sleep((next - now).to_std().unwrap_or(Duration::from_secs(1))).await;
        // Guard against waking a little early.
        if Utc::now() < next {
            continue;
        }
        for name in jobs_at(next.hour()) {
            if let Some((_, lock)) = locks.iter().find(|(n, _)| n == name) {
                tokio::spawn(run_with_retry(name, db.clone(), http.clone(), config.clone(), lock.clone()));
            }
        }
        tokio::time::sleep(Duration::from_secs(61)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_next_run() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        assert_eq!(next_run_after(t("2026-12-06T06:30:00Z")), t("2026-12-06T07:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T11:00:00Z")), t("2026-12-06T17:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T17:00:00Z")), t("2026-12-06T18:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T18:00:00Z")), t("2026-12-06T19:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T19:00:00Z")), t("2026-12-06T22:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T23:30:00Z")), t("2026-12-07T00:00:00Z"));
        assert_eq!(jobs_at(18).len(), 9);
        assert_eq!(jobs_at(17), ["sync_apt_trades"]);
        assert_eq!(
            jobs_at(1),
            ["sync_exchange_rates", "sync_interest_rates", "sync_market_data", "sync_disclosures", "sync_apt_subscriptions"]
        );
        assert_eq!(jobs_at(5), ["sync_disclosures"]);
        assert!(jobs_at(15).is_empty());
        assert_eq!(all_jobs().len(), 12);
        assert_eq!(hours_of("sync_analytics"), [18]);
        assert_eq!(longest_gap_hours("sync_analytics"), 24);
        assert_eq!(longest_gap_hours("sync_exchange_rates"), 11);
        assert_eq!(longest_gap_hours("sync_disclosures"), 11);
    }

    #[test]
    fn finds_missed_runs() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        assert_eq!(last_due("sync_analytics", t("2026-12-07T17:59:00Z")), Some(t("2026-12-06T18:00:00Z")));
        assert_eq!(last_due("sync_analytics", t("2026-12-07T18:00:00Z")), Some(t("2026-12-07T18:00:00Z")));
        assert_eq!(last_due("sync_exchange_rates", t("2026-12-07T05:00:00Z")), Some(t("2026-12-07T01:00:00Z")));
        let now = t("2026-12-07T18:20:00Z");
        let rows = vec![
            // Restarted during the 18:00 run: last success was yesterday.
            ("sync_analytics".to_string(), Some(t("2026-12-06T18:00:08Z"))),
            ("sync_indexnow".to_string(), Some(t("2026-12-06T19:00:10Z"))),
            ("sync_disclosures".to_string(), Some(t("2026-12-07T11:00:01Z"))),
            ("sync_history_data".to_string(), None),
        ];
        assert_eq!(missed(now, &rows), ["sync_analytics", "sync_history_data"]);
    }
}
