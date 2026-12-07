//! Server monitoring data for /admin/system/: host samples every 5 minutes
//! (`server_metric`) and the outcome of every scheduler job run
//! (`scheduler_job_status`). Both are written by the scheduler process.

use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use crate::config::Config;
use crate::sysinfo;

pub const SAMPLE_EVERY: Duration = Duration::from_secs(5 * 60);
pub const KEEP_DAYS: i32 = 14;

/// Take one host sample (CPU over one second) and store it.
pub async fn sample(db: &sqlx::PgPool) -> anyhow::Result<()> {
    let cpu = sysinfo::cpu_percent(Duration::from_secs(1)).await;
    let load = sysinfo::load();
    let mem = sysinfo::memory();
    let disk = sysinfo::disk("/", Path::new("/"));
    let temp = sysinfo::temperature_c();
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO server_metric (taken_at, cpu_percent, load1, load5, load15, mem_used, mem_total, swap_used, swap_total,
                                    disk_used, disk_total, temp_c)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT (taken_at) DO NOTHING",
    )
    .bind(now)
    .bind(cpu.map(|v| v as f32))
    .bind(load.map(|l| l.one as f32))
    .bind(load.map(|l| l.five as f32))
    .bind(load.map(|l| l.fifteen as f32))
    .bind(mem.map(|m| m.used() as i64))
    .bind(mem.map(|m| m.total as i64))
    .bind(mem.map(|m| m.swap_used() as i64))
    .bind(mem.map(|m| m.swap_total as i64))
    .bind(disk.as_ref().map(|d| d.used as i64))
    .bind(disk.as_ref().map(|d| (d.used + d.available) as i64))
    .bind(temp.map(|t| t as f32))
    .execute(db)
    .await?;
    sqlx::query("DELETE FROM server_metric WHERE taken_at < now() - make_interval(days => $1)").bind(KEEP_DAYS).execute(db).await?;
    Ok(())
}

/// Sample at every 5-minute mark until the process ends.
pub async fn sample_forever(db: sqlx::PgPool) {
    loop {
        let step = SAMPLE_EVERY.as_secs() as i64;
        let now = Utc::now().timestamp();
        let wait = step - now.rem_euclid(step);
        tokio::time::sleep(Duration::from_secs(wait as u64)).await;
        if let Err(e) = sample(&db).await {
            tracing::warn!("server sample failed: {e:#}");
        }
    }
}

static URL: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(https?://[^/\s?]+)[^\s]*").unwrap());

/// Error text safe to store and show: configured secrets are masked and
/// URLs are cut to their host (API keys travel in paths and query strings).
pub fn scrub(message: &str, secrets: &[&str]) -> String {
    let mut text = message.to_string();
    for secret in secrets.iter().filter(|s| s.len() >= 6) {
        text = text.replace(secret, "***");
    }
    let text = URL.replace_all(&text, "$1/…").to_string();
    crate::util::truncate_chars(&text, 500)
}

fn secrets(config: &Config) -> [&str; 7] {
    [
        &config.dart_api_key,
        &config.ecos_api_key,
        &config.fred_api_key,
        &config.finlife_api_key,
        &config.discord_webhook_url,
        &config.google_service_account_json,
        &config.secret_key,
    ]
}

async fn record_start(db: &sqlx::PgPool, job: &str, at: DateTime<Utc>) {
    let result = sqlx::query(
        "INSERT INTO scheduler_job_status (job, last_started_at, ok) VALUES ($1, $2, NULL)
         ON CONFLICT (job) DO UPDATE SET last_started_at = $2, ok = NULL",
    )
    .bind(job)
    .bind(at)
    .execute(db)
    .await;
    if let Err(e) = result {
        tracing::warn!("could not record start of {job}: {e}");
    }
}

async fn record_finish(db: &sqlx::PgPool, job: &str, ok: bool, message: &str, elapsed: Duration) {
    let result = sqlx::query(
        "UPDATE scheduler_job_status SET last_finished_at = now(), ok = $2, message = $3, duration_ms = $4,
                last_success_at = CASE WHEN $2 THEN now() ELSE last_success_at END,
                failures = CASE WHEN $2 THEN 0 ELSE failures + 1 END
         WHERE job = $1",
    )
    .bind(job)
    .bind(ok)
    .bind(message)
    .bind(elapsed.as_millis() as i64)
    .execute(db)
    .await;
    if let Err(e) = result {
        tracing::warn!("could not record result of {job}: {e}");
    }
}

/// Run a job and keep its outcome in `scheduler_job_status`.
pub async fn run_recorded(name: &str, db: &sqlx::PgPool, http: &reqwest::Client, config: &Config) -> anyhow::Result<()> {
    let started = Instant::now();
    record_start(db, name, Utc::now()).await;
    let result = super::scheduler::run_job(name, db, http, config).await;
    let message = match &result {
        Ok(()) => "완료".to_string(),
        Err(e) => scrub(&format!("{e:#}"), &secrets(config)),
    };
    record_finish(db, name, result.is_ok(), &message, started.elapsed()).await;
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn scrubs_secrets_and_urls() {
        let msg = "ECOS request failed: https://ecos.bok.or.kr/api/StatisticSearch/ABCDEF1234/json/kr/1/10 status 500 (key ABCDEF1234)";
        assert_eq!(super::scrub(msg, &["ABCDEF1234", ""]), "ECOS request failed: https://ecos.bok.or.kr/… status 500 (key ***)");
        assert_eq!(super::scrub("x?crtfc_key=1 http://a.b?k=v", &[]), "x?crtfc_key=1 http://a.b/…");
    }
}
