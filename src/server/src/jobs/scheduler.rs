//! The `scheduler` process: runs the two daily data jobs at 18:00 UTC
//! (03:00 KST), like the old cron entries, and retries a failed job every
//! hour until it succeeds.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Timelike, Utc};
use tokio::sync::Mutex;

use crate::config::Config;

const RETRY_DELAY: Duration = Duration::from_secs(60 * 60);

pub fn next_run_after(now: DateTime<Utc>) -> DateTime<Utc> {
    let today_run = now.date_naive().and_hms_opt(18, 0, 0).unwrap().and_utc();
    if now < today_run { today_run } else { today_run + chrono::Duration::days(1) }
}

pub async fn run_job(name: &str, db: &sqlx::PgPool, http: &reqwest::Client, config: &Config) -> anyhow::Result<()> {
    match name {
        "sync_finance_calendar" => {
            let n = super::dart_calendar::sync(db, http, &config.dart_api_key).await?;
            println!("Saved {n} upcoming IPO schedule(s).");
            Ok(())
        }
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
        match run_job(name, &db, &http, &config).await {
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
    let locks = [Arc::new(Mutex::new(())), Arc::new(Mutex::new(()))];
    loop {
        let now = Utc::now();
        let next = next_run_after(now);
        println!("Next data sync at {next} (03:00 KST).");
        tokio::time::sleep((next - now).to_std().unwrap_or(Duration::from_secs(1))).await;
        // Guard against waking a little early.
        if Utc::now().hour() != 18 && Utc::now() < next {
            continue;
        }
        for (i, name) in ["sync_finance_calendar", "sync_macro_data"].into_iter().enumerate() {
            tokio::spawn(run_with_retry(name, db.clone(), http.clone(), config.clone(), locks[i].clone()));
        }
        tokio::time::sleep(Duration::from_secs(61)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_next_18_utc() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        assert_eq!(next_run_after(t("2026-12-06T06:00:00Z")), t("2026-12-06T18:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T18:00:00Z")), t("2026-12-07T18:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T19:30:00Z")), t("2026-12-07T18:00:00Z"));
    }
}
