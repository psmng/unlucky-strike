//! Server monitoring data for /admin/system/: host samples every 5 minutes
//! (`server_metric`) and the outcome of every scheduler job run
//! (`scheduler_job_status` for the latest, `scheduler_job_run` for history). Both are written by the scheduler process.
//! `process_metric` holds the memory of the web and scheduler processes,
//! each written by the process itself.

use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use crate::config::Config;
use crate::jobs::scheduler::Trigger;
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
    // The host sample is what alerts and the "scheduler alive" check use,
    // so a failure here is only logged.
    if let Err(e) = record_process(db, SCHEDULER).await {
        tracing::warn!("scheduler memory sample failed: {e:#}");
    }
    Ok(())
}

/// Process names in `process_metric`.
pub const WEB: &str = "web";
pub const SCHEDULER: &str = "scheduler";

/// Store this process's resident memory and thread count under `name`.
pub async fn record_process(db: &sqlx::PgPool, name: &str) -> anyhow::Result<()> {
    let process = sysinfo::process();
    sqlx::query("INSERT INTO process_metric (process, taken_at, rss, threads) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING")
        .bind(name)
        .bind(Utc::now())
        .bind(process.rss as i64)
        .bind(process.threads as i32)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM process_metric WHERE process = $1 AND taken_at < now() - make_interval(days => $2)")
        .bind(name)
        .bind(KEEP_DAYS)
        .execute(db)
        .await?;
    Ok(())
}

/// Seconds until the next 5-minute mark.
fn until_next_sample() -> Duration {
    let step = SAMPLE_EVERY.as_secs() as i64;
    Duration::from_secs((step - Utc::now().timestamp().rem_euclid(step)) as u64)
}

/// Web process: record its own memory at every 5-minute mark.
pub async fn record_web_forever(db: sqlx::PgPool) {
    loop {
        tokio::time::sleep(until_next_sample()).await;
        if let Err(e) = record_process(&db, WEB).await {
            tracing::warn!("web memory sample failed: {e:#}");
        }
    }
}

/// Sample at every 5-minute mark until the process ends, then run the
/// Discord alert checks. When the database itself fails twice in a row
/// (alert state lives there), that is posted straight away.
pub async fn sample_forever(db: sqlx::PgPool, config: Config) {
    let http = super::http_client();
    let mut checker = super::alerts::Checker::default();
    let mut db_failures = 0u32;
    let mut db_alerted = false;
    loop {
        tokio::time::sleep(until_next_sample()).await;
        match sample(&db).await {
            Ok(()) => {
                if db_alerted
                    && super::alerts::post(&http, &config.server_alert_webhook_url, &config.site_url, &["✅ 해결 DB 기록 실패".into()])
                        .await
                        .is_ok()
                {
                    db_alerted = false;
                }
                db_failures = 0;
                super::alerts::scheduler_round(&db, &http, &config, &mut checker).await;
            }
            Err(e) => {
                tracing::warn!("server sample failed: {e:#}");
                db_failures += 1;
                if db_failures >= super::alerts::DOWN_CHECKS && !db_alerted {
                    let line = format!("🔴 DB 기록 실패: {} ({db_failures}회 연속)", scrub(&format!("{e:#}"), &secrets(&config)));
                    db_alerted = super::alerts::post(&http, &config.server_alert_webhook_url, &config.site_url, &[line]).await.is_ok();
                }
            }
        }
    }
}

pub fn site_host(site_url: &str) -> String {
    let rest = site_url.split_once("://").map(|(_, r)| r).unwrap_or(site_url);
    rest.split(['/', ':']).next().unwrap_or("").to_string()
}

/// Connect time to another container, or why it failed.
pub async fn reach(addr: &str) -> Result<u128, String> {
    let start = Instant::now();
    match tokio::time::timeout(Duration::from_secs(2), tokio::net::TcpStream::connect(addr)).await {
        Ok(Ok(_)) => Ok(start.elapsed().as_millis()),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Err("연결 거부 (컨테이너는 있으나 포트가 닫힘)".into()),
        Ok(Err(_)) => Err("컨테이너를 찾을 수 없음 (꺼져 있거나 이름이 다름)".into()),
        Err(_) => Err("2초 안에 응답 없음".into()),
    }
}

/// Days until the certificate nginx serves for `host` expires, and its
/// expiry date. The chain is not verified: only the dates are read.
fn tls_expiry(addr: &str, host: &str) -> Result<(i32, String), String> {
    use openssl::asn1::Asn1Time;
    use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode};
    use std::net::ToSocketAddrs;
    let sock = addr.to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or("nginx 컨테이너를 찾을 수 없음")?;
    let tcp = std::net::TcpStream::connect_timeout(&sock, Duration::from_secs(2)).map_err(|_| "nginx 443 포트에 연결할 수 없음")?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(3)));
    let mut builder = SslConnector::builder(SslMethod::tls_client()).map_err(|e| e.to_string())?;
    builder.set_verify(SslVerifyMode::NONE);
    let config = builder.build().configure().map_err(|e| e.to_string())?.verify_hostname(false);
    let stream = config.connect(host, tcp).map_err(|_| "TLS 연결 실패")?;
    let cert = stream.ssl().peer_certificate().ok_or("인증서를 받지 못함")?;
    let now = Asn1Time::days_from_now(0).map_err(|e| e.to_string())?;
    let diff = now.diff(cert.not_after()).map_err(|e| e.to_string())?;
    let not_after = cert.not_after().to_string();
    let date = chrono::NaiveDateTime::parse_from_str(&not_after.replace("  ", " "), "%b %d %H:%M:%S %Y GMT")
        .map(|d| d.and_utc().with_timezone(&chrono_tz::Asia::Seoul).format("%Y-%m-%d").to_string())
        .unwrap_or(not_after);
    Ok((diff.days, date))
}

pub async fn tls_check(addr: &'static str, site_url: &str) -> Result<(i32, String), String> {
    let host = site_host(site_url);
    let task = tokio::task::spawn_blocking(move || tls_expiry(addr, &host));
    match tokio::time::timeout(Duration::from_secs(5), task).await {
        Ok(Ok(result)) => result,
        _ => Err("5초 안에 응답 없음".into()),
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

fn secrets(config: &Config) -> [&str; 11] {
    [
        &config.dart_api_key,
        &config.data_go_kr_api_key,
        &config.reb_api_key,
        &config.indexnow_key,
        &config.ecos_api_key,
        &config.fred_api_key,
        &config.finlife_api_key,
        &config.discord_webhook_url,
        &config.server_alert_webhook_url,
        &config.google_service_account_json,
        &config.secret_key,
    ]
}

/// Days of `scheduler_job_run` history kept.
pub const RUN_KEEP_DAYS: i32 = 60;

/// Mark `job` as running in both tables; returns the history row id.
async fn record_start(db: &sqlx::PgPool, job: &str, trigger: Trigger, at: DateTime<Utc>) -> Option<i64> {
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
    let _ = sqlx::query("DELETE FROM scheduler_job_run WHERE started_at < now() - make_interval(days => $1)")
        .bind(RUN_KEEP_DAYS)
        .execute(db)
        .await;
    let id: Result<(i64,), _> = sqlx::query_as("INSERT INTO scheduler_job_run (job, trigger, started_at) VALUES ($1, $2, $3) RETURNING id")
        .bind(job)
        .bind(trigger.as_str())
        .bind(at)
        .fetch_one(db)
        .await;
    match id {
        Ok((id,)) => Some(id),
        Err(e) => {
            tracing::warn!("could not record run of {job}: {e}");
            None
        }
    }
}

async fn record_finish(db: &sqlx::PgPool, job: &str, run: Option<i64>, ok: bool, message: &str, elapsed: Duration) {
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
    if let Some(id) = run {
        let result = sqlx::query("UPDATE scheduler_job_run SET finished_at = now(), ok = $2, message = $3, duration_ms = $4 WHERE id = $1")
            .bind(id)
            .bind(ok)
            .bind(message)
            .bind(elapsed.as_millis() as i64)
            .execute(db)
            .await;
        if let Err(e) = result {
            tracing::warn!("could not record run result of {job}: {e}");
        }
    }
}

/// When `job` started, if the scheduler (or another `sync-*`) is running it
/// right now. Runs older than 6 hours, or closed as interrupted, don't count.
pub async fn running_since(db: &sqlx::PgPool, job: &str) -> sqlx::Result<Option<DateTime<Utc>>> {
    let row: Option<(DateTime<Utc>,)> = sqlx::query_as(
        "SELECT last_started_at FROM scheduler_job_status
         WHERE job = $1 AND ok IS NULL AND (last_finished_at IS NULL OR last_finished_at < last_started_at)
           AND last_started_at > now() - interval '6 hours'",
    )
    .bind(job)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| r.0))
}

/// Run a job and keep its outcome in `scheduler_job_status` and
/// `scheduler_job_run`.
pub async fn run_recorded(name: &str, trigger: Trigger, db: &sqlx::PgPool, http: &reqwest::Client, config: &Config) -> anyhow::Result<()> {
    let started = Instant::now();
    let run = record_start(db, name, trigger, Utc::now()).await;
    let result = super::scheduler::run_job(name, db, http, config).await;
    let message = match &result {
        Ok(()) => "완료".to_string(),
        Err(e) => scrub(&format!("{e:#}"), &secrets(config)),
    };
    record_finish(db, name, run, result.is_ok(), &message, started.elapsed()).await;
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn scrubs_secrets_and_urls() {
        let msg = "ECOS request failed: https://ecos.bok.or.kr/api/StatisticSearch/ABCDEF1234/json/kr/1/10 status 500 (key ABCDEF1234)";
        assert_eq!(super::scrub(msg, &["ABCDEF1234", ""]), "ECOS request failed: https://ecos.bok.or.kr/… status 500 (key ***)");
        assert_eq!(super::scrub("x?crtfc_key=1 http://a.b?k=v", &[]), "x?crtfc_key=1 http://a.b/…");
        assert_eq!(super::site_host("https://unluckystrike.com"), "unluckystrike.com");
        assert_eq!(super::site_host("http://localhost:8000/x"), "localhost");
    }
}
