//! The `scheduler` process: runs the daily data jobs at 18:00 UTC
//! (03:00 KST), like the old cron entries, OpenDART disclosures hourly in
//! Korean business hours, and the exchange rate job also at
//! 01:00 and 07:00 UTC (10:00 and 16:00 KST) so rate pages show the day's
//! rate (interest rates and market indices too). GA4 / Search Console
//! analytics for the admin dashboard run with the daily jobs (청약 notices also
//! with the intraday ones), apartment rents at 15:00 UTC (00:00 KST) and
//! trades at 17:00 UTC (02:00 KST), the weekly apartment price index at
//! 06:00 UTC (15:00 KST, after the Thursday 14:00 release), 로또 results at
//! 12:00 and 14:00 UTC (21:00 and 23:00 KST, after the Saturday draw), and new or
//! changed sitemap URLs go to IndexNow at 19:00 UTC (04:00 KST). A failed job is retried every hour until it succeeds.
//! Every run is recorded in `scheduler_job_status`, and the host is sampled
//! every 5 minutes into `server_metric` (see `monitor.rs`, /admin/system/).
//! "지금 실행" requests from /admin/system/jobs/<job>/ are picked up from
//! `scheduler_job_request` every 10 seconds.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{DateTime, Timelike, Utc};
use tokio::sync::{Mutex, Notify, OwnedMutexGuard};

use crate::config::Config;

pub const RETRY_DELAY: Duration = Duration::from_secs(60 * 60);
const CATCH_UP_DELAY: Duration = Duration::from_secs(2 * 60);
/// How often the scheduler looks for "지금 실행" requests.
pub const REQUEST_POLL: Duration = Duration::from_secs(10);
/// A request still waiting after this long is dropped as stale (the
/// scheduler was down), so an old tap does not start a job hours later.
pub const REQUEST_EXPIRE_MINUTES: i64 = 60;
/// Message on runs and statuses cut off by a scheduler restart.
pub const INTERRUPTED: &str = "scheduler가 다시 시작되어 중단됨";

/// A job the scheduler (or `unluckystrike sync-*`) can run. Adding a job:
/// an entry here, a `run_job` arm, and its hours in `SCHEDULE` (a test
/// checks that every scheduled job is listed here). /admin/system/jobs/
/// picks it up from this list on the next deploy.
pub struct JobInfo {
    pub name: &'static str,
    /// What it collects, and from where, as shown in the admin.
    pub label: &'static str,
    /// Section on /admin/system/jobs/.
    pub group: &'static str,
}

pub const GROUPS: &[&str] = &["금융 시장", "공시·금융상품", "부동산", "생활 정보", "사이트 운영"];

pub const JOBS: &[JobInfo] = &[
    JobInfo { name: "sync_exchange_rates", label: "환율 (ECOS)", group: "금융 시장" },
    JobInfo { name: "sync_interest_rates", label: "금리 (ECOS)", group: "금융 시장" },
    JobInfo {
        name: "sync_market_data", label: "코스피·코스닥·유가·미국 금리·경제지표 (ECOS, FRED)", group: "금융 시장"
    },
    JobInfo { name: "sync_macro_data", label: "거시지표·알림 (ECOS, FRED)", group: "금융 시장" },
    JobInfo { name: "sync_history_data", label: "장기 시계열 (ECOS, FRED)", group: "금융 시장" },
    JobInfo { name: "sync_disclosures", label: "공시 (OpenDART)", group: "공시·금융상품" },
    JobInfo { name: "sync_finance_calendar", label: "공모주 청약 일정 (OpenDART)", group: "공시·금융상품" },
    JobInfo { name: "sync_financial_products", label: "예금·적금·대출 상품 (금감원)", group: "공시·금융상품" },
    JobInfo { name: "sync_apt_subscriptions", label: "아파트 청약 (청약홈)", group: "부동산" },
    JobInfo { name: "sync_apt_trades", label: "아파트 실거래가 (국토교통부)", group: "부동산" },
    JobInfo { name: "sync_apt_rents", label: "아파트 전월세 실거래가 (국토교통부)", group: "부동산" },
    JobInfo { name: "sync_apt_complexes", label: "아파트 단지별 시세 집계 (매매·전월세 표에서)", group: "부동산" },
    JobInfo { name: "sync_price_index", label: "주간 아파트 가격지수 (한국부동산원)", group: "부동산" },
    JobInfo { name: "sync_lotto", label: "로또 당첨번호·당첨금 (동행복권)", group: "생활 정보" },
    JobInfo { name: "sync_analytics", label: "방문 분석 (GA4, Search Console)", group: "사이트 운영" },
    JobInfo { name: "sync_indexnow", label: "IndexNow 제출", group: "사이트 운영" },
];

pub fn info(job: &str) -> Option<&'static JobInfo> {
    JOBS.iter().find(|j| j.name == job)
}

/// Why a run started, kept in `scheduler_job_run.trigger`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Schedule,
    Retry,
    CatchUp,
    /// `unluckystrike sync-*` on the server.
    Manual,
    /// "지금 실행" on /admin/system/jobs/<job>/.
    Admin,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Trigger::Schedule => "schedule",
            Trigger::Retry => "retry",
            Trigger::CatchUp => "catch_up",
            Trigger::Manual => "manual",
            Trigger::Admin => "admin",
        }
    }

    pub fn label(code: &str) -> &'static str {
        match code {
            "schedule" => "정기",
            "retry" => "재시도",
            "catch_up" => "보충",
            "manual" => "수동",
            "admin" => "관리 화면",
            _ => "기타",
        }
    }
}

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
    "sync_lotto",
];
const INTRADAY: &[&str] = &["sync_exchange_rates", "sync_interest_rates", "sync_market_data", "sync_disclosures", "sync_apt_subscriptions"];
/// Apartment trades alone at 02:00 KST: thousands of calls, done before the
/// 03:00 KST daily jobs and the 04:30 KST backup.
const APT_TRADES: &[&str] = &["sync_apt_trades"];
/// Rents alone at 00:00 KST, done before the trades (same portal, own quota).
const APT_RENTS: &[&str] = &["sync_apt_rents"];
/// R-ONE publishes the weekly index on Thursdays at 14:00 KST; a daily run
/// after that is a handful of calls and picks up revisions.
const PRICE_INDEX: &[&str] = &["sync_disclosures", "sync_price_index"];
const DISCLOSURES: &[&str] = &["sync_disclosures"];
/// 아파트 단지 summaries alone at 06:00 KST: DB only, after the 00:00 KST
/// rents and 02:00 KST trades, away from the busy 03:00 KST daily jobs.
const APT_COMPLEXES: &[&str] = &["sync_apt_complexes"];
/// 로또 is drawn on Saturdays at 20:35 KST: look at 21:00 and 23:00 KST (and
/// with the 03:00 KST daily jobs, for prizes announced late). The schedule
/// has no weekdays, so it runs daily, but when no round or prize is missing
/// it only reads the DB and makes no request to 동행복권.
const LOTTO: &[&str] = &["sync_lotto"];
/// An hour after the daily data jobs, so sitemap lastmod values are fresh.
const INDEXNOW: &[&str] = &["sync_indexnow"];
const SCHEDULE: &[(u32, &[&str])] = &[
    (0, DISCLOSURES),
    (1, INTRADAY),
    (2, DISCLOSURES),
    (3, DISCLOSURES),
    (4, DISCLOSURES),
    (5, DISCLOSURES),
    (6, PRICE_INDEX),
    (7, INTRADAY),
    (8, DISCLOSURES),
    (9, DISCLOSURES),
    (10, DISCLOSURES),
    (11, DISCLOSURES),
    (12, LOTTO),
    (14, LOTTO),
    (15, APT_RENTS),
    (17, APT_TRADES),
    (18, DAILY),
    (19, INDEXNOW),
    (21, APT_COMPLEXES),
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

/// The next scheduled run of `job` after `now`, if it has a schedule.
pub fn next_run_of(job: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let day = now.date_naive();
    hours_of(job)
        .into_iter()
        .flat_map(|h| [0, 1].map(|d| (day + chrono::Duration::days(d)).and_hms_opt(h, 0, 0).unwrap().and_utc()))
        .filter(|t| *t > now)
        .min()
}

/// Scheduled runs from `now` up to 24 hours ahead: (time, jobs).
pub fn upcoming(now: DateTime<Utc>) -> Vec<(DateTime<Utc>, &'static [&'static str])> {
    let day = now.date_naive();
    let mut out: Vec<(DateTime<Utc>, &'static [&'static str])> = SCHEDULE
        .iter()
        .flat_map(|(h, jobs)| [0, 1].map(|d| ((day + chrono::Duration::days(d)).and_hms_opt(*h, 0, 0).unwrap().and_utc(), *jobs)))
        .filter(|(t, _)| *t > now && *t <= now + chrono::Duration::hours(24))
        .collect();
    out.sort_by_key(|(t, _)| *t);
    out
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
        "sync_apt_rents" => super::apt_rent::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_apt_complexes" => super::apt_complex::sync(db).await,
        "sync_price_index" => super::price_index::sync(db, http, &config.reb_api_key).await,
        "sync_lotto" => super::lotto::sync(db, http).await,
        "sync_macro_data" => {
            let keys =
                super::macro_data::Keys { ecos: &config.ecos_api_key, fred: &config.fred_api_key, discord: &config.discord_webhook_url };
            super::macro_data::sync(db, http, &keys).await
        }
        other => anyhow::bail!("unknown job {other}"),
    }
}

/// What the scheduler shares with every job task.
#[derive(Clone)]
struct Ctx {
    db: sqlx::PgPool,
    http: reqwest::Client,
    config: Config,
}

/// One job's run state: held while the job runs or waits for its hourly
/// retry, so the same job never runs twice at once.
#[derive(Default)]
struct Slot {
    lock: Arc<Mutex<()>>,
    /// Set while the job sleeps before its hourly retry.
    waiting: AtomicBool,
    /// Ends that sleep early ("지금 실행").
    wake: Notify,
}

/// What happened to a start request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Started,
    /// The job was waiting for its hourly retry and runs now instead.
    Woke,
    /// Already running (or waiting, for a non-admin trigger): skipped.
    Busy,
}

impl Start {
    pub fn as_str(self) -> &'static str {
        match self {
            Start::Started => "started",
            Start::Woke => "woke",
            Start::Busy => "busy",
        }
    }
}

/// Start `name` unless it is already running. An admin request also cuts
/// short a pending hourly retry, so a job can be re-run right after its
/// cause is fixed.
fn start(name: &'static str, trigger: Trigger, ctx: &Ctx, slot: &Arc<Slot>) -> Start {
    match slot.lock.clone().try_lock_owned() {
        Ok(guard) => {
            tokio::spawn(run_with_retry(name, trigger, ctx.clone(), slot.clone(), guard));
            Start::Started
        }
        Err(_) if trigger == Trigger::Admin && slot.waiting.load(Ordering::SeqCst) => {
            slot.wake.notify_one();
            Start::Woke
        }
        Err(_) => {
            println!("{name} is already running; skipping.");
            Start::Busy
        }
    }
}

/// Run until success, waiting an hour between attempts. A job that is
/// still retrying when the next day's run comes around is not started twice.
async fn run_with_retry(name: &'static str, trigger: Trigger, ctx: Ctx, slot: Arc<Slot>, guard: OwnedMutexGuard<()>) {
    let _guard = guard;
    let mut trigger = trigger;
    loop {
        println!("Running {name}.");
        let result = super::monitor::run_recorded(name, trigger, &ctx.db, &ctx.http, &ctx.config).await;
        trigger = Trigger::Retry;
        match result {
            Ok(()) => {
                println!("{name} completed successfully.");
                return;
            }
            Err(e) => {
                eprintln!("{name} failed: {e:#}; retrying in {} seconds.", RETRY_DELAY.as_secs());
                slot.waiting.store(true, Ordering::SeqCst);
                let woken = tokio::select! {
                    _ = tokio::time::sleep(RETRY_DELAY) => false,
                    _ = slot.wake.notified() => true,
                };
                slot.waiting.store(false, Ordering::SeqCst);
                if woken {
                    println!("{name}: retrying now on request.");
                    trigger = Trigger::Admin;
                }
            }
        }
    }
}

/// Close the records of runs that a restart cut off (the process was
/// stopped mid-run, so nothing wrote their end), so the admin shows them as
/// interrupted at once instead of "running" until the stall timeout. A
/// manual `sync-*` run is a separate process and is left alone.
pub async fn close_interrupted(db: &sqlx::PgPool) -> sqlx::Result<u64> {
    let closed = sqlx::query(
        "UPDATE scheduler_job_status s SET last_finished_at = now(), message = $1
         WHERE s.ok IS NULL AND (s.last_finished_at IS NULL OR s.last_finished_at < s.last_started_at)
           AND NOT EXISTS (SELECT 1 FROM scheduler_job_run r
                           WHERE r.job = s.job AND r.started_at = s.last_started_at AND r.trigger = 'manual')",
    )
    .bind(INTERRUPTED)
    .execute(db)
    .await?
    .rows_affected();
    sqlx::query("UPDATE scheduler_job_run SET finished_at = now(), message = $1 WHERE finished_at IS NULL AND trigger <> 'manual'")
        .bind(INTERRUPTED)
        .execute(db)
        .await?;
    Ok(closed)
}

/// Pending "지금 실행" requests, marked as picked: (id, job, still fresh).
async fn take_requests(db: &sqlx::PgPool) -> sqlx::Result<Vec<(i64, String, bool)>> {
    sqlx::query_as(
        "UPDATE scheduler_job_request
            SET picked_at = now(), outcome = CASE WHEN requested_at < now() - make_interval(mins => $1) THEN 'expired' END
          WHERE picked_at IS NULL
         RETURNING id, job, outcome IS NULL",
    )
    .bind(REQUEST_EXPIRE_MINUTES as i32)
    .fetch_all(db)
    .await
}

async fn serve_requests(ctx: Ctx, slots: Arc<Vec<(&'static str, Arc<Slot>)>>) {
    loop {
        tokio::time::sleep(REQUEST_POLL).await;
        let requests = match take_requests(&ctx.db).await {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!("could not read job requests: {e}");
                continue;
            }
        };
        for (id, job, fresh) in requests {
            if !fresh {
                println!("Dropped a stale run request for {job}.");
                continue;
            }
            let outcome = match slots.iter().find(|(n, _)| *n == job) {
                Some((name, slot)) => {
                    println!("Run of {name} requested from the admin.");
                    start(name, Trigger::Admin, &ctx, slot).as_str()
                }
                None => "unknown",
            };
            let _ =
                sqlx::query("UPDATE scheduler_job_request SET outcome = $2 WHERE id = $1").bind(id).bind(outcome).execute(&ctx.db).await;
        }
    }
}

pub async fn run_forever(db: sqlx::PgPool, config: Config) -> anyhow::Result<()> {
    let ctx = Ctx { db: db.clone(), http: super::http_client(), config: config.clone() };
    match close_interrupted(&db).await {
        Ok(0) => {}
        Ok(n) => println!("Marked {n} job run(s) cut off by the last restart as interrupted."),
        Err(e) => tracing::warn!("could not close interrupted runs: {e}"),
    }
    tokio::spawn(super::monitor::sample_forever(db.clone(), config.clone()));
    // Every registered job, scheduled or not, so admin requests reach them all.
    let slots: Arc<Vec<(&'static str, Arc<Slot>)>> = Arc::new(JOBS.iter().map(|j| (j.name, Arc::new(Slot::default()))).collect());
    let slot = |name: &str| slots.iter().find(|(n, _)| *n == name).map(|(n, s)| (*n, s.clone()));
    tokio::spawn(serve_requests(ctx.clone(), slots.clone()));
    // Catch up on runs missed while the scheduler was down, after a short
    // pause so a deploy can finish restarting the other containers.
    {
        let (ctx, slots) = (ctx.clone(), slots.clone());
        tokio::spawn(async move {
            tokio::time::sleep(CATCH_UP_DELAY).await;
            let rows: Vec<(String, Option<DateTime<Utc>>)> =
                sqlx::query_as("SELECT job, last_success_at FROM scheduler_job_status").fetch_all(&ctx.db).await.unwrap_or_default();
            for name in missed(Utc::now(), &rows) {
                println!("Catching up on {name} (missed while the scheduler was down).");
                if let Some((name, slot)) = slots.iter().find(|(n, _)| *n == name) {
                    start(name, Trigger::CatchUp, &ctx, slot);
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
            if let Some((name, slot)) = slot(name) {
                start(name, Trigger::Schedule, &ctx, &slot);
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
        assert_eq!(next_run_after(t("2026-12-06T11:00:00Z")), t("2026-12-06T12:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T12:00:00Z")), t("2026-12-06T14:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T14:00:00Z")), t("2026-12-06T15:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T15:00:00Z")), t("2026-12-06T17:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T17:00:00Z")), t("2026-12-06T18:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T18:00:00Z")), t("2026-12-06T19:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T19:00:00Z")), t("2026-12-06T21:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T23:30:00Z")), t("2026-12-07T00:00:00Z"));
        assert_eq!(jobs_at(18).len(), 10);
        assert_eq!(jobs_at(12), ["sync_lotto"]);
        assert_eq!(hours_of("sync_lotto"), [12, 14, 18]);
        assert_eq!(jobs_at(21), ["sync_apt_complexes"]);
        assert_eq!(jobs_at(17), ["sync_apt_trades"]);
        assert_eq!(
            jobs_at(1),
            ["sync_exchange_rates", "sync_interest_rates", "sync_market_data", "sync_disclosures", "sync_apt_subscriptions"]
        );
        assert_eq!(jobs_at(5), ["sync_disclosures"]);
        assert_eq!(jobs_at(15), ["sync_apt_rents"]);
        assert_eq!(jobs_at(6), ["sync_disclosures", "sync_price_index"]);
        assert!(jobs_at(13).is_empty());
        assert_eq!(all_jobs().len(), 16);
        assert_eq!(hours_of("sync_analytics"), [18]);
        assert_eq!(longest_gap_hours("sync_analytics"), 24);
        assert_eq!(longest_gap_hours("sync_exchange_rates"), 11);
        assert_eq!(longest_gap_hours("sync_disclosures"), 11);
    }

    #[test]
    fn every_scheduled_job_is_registered() {
        for job in all_jobs() {
            let info = info(job).unwrap_or_else(|| panic!("{job} is scheduled but missing from JOBS"));
            assert!(GROUPS.contains(&info.group), "{job}: unknown group {}", info.group);
        }
        let mut names: Vec<&str> = JOBS.iter().map(|j| j.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), JOBS.len(), "duplicate job in JOBS");
    }

    #[test]
    fn next_and_upcoming_runs() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        assert_eq!(next_run_of("sync_analytics", t("2026-12-07T18:00:00Z")), Some(t("2026-12-08T18:00:00Z")));
        assert_eq!(next_run_of("sync_exchange_rates", t("2026-12-07T05:00:00Z")), Some(t("2026-12-07T07:00:00Z")));
        assert_eq!(next_run_of("no_such_job", t("2026-12-07T05:00:00Z")), None);
        let next = upcoming(t("2026-12-07T16:30:00Z"));
        assert_eq!(hours_of("sync_price_index"), [6]);
        assert_eq!(next.first().map(|(at, jobs)| (*at, jobs.to_vec())), Some((t("2026-12-07T17:00:00Z"), vec!["sync_apt_trades"])));
        assert_eq!(next.len(), SCHEDULE.len());
        assert_eq!(Trigger::label(Trigger::CatchUp.as_str()), "보충");
        assert_eq!(Trigger::label(Trigger::Admin.as_str()), "관리 화면");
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

    #[tokio::test]
    async fn admin_request_wakes_a_waiting_retry_but_not_a_running_job() {
        let db = sqlx::postgres::PgPoolOptions::new().connect_lazy("postgres://localhost/unused").unwrap();
        let ctx = Ctx { db, http: crate::jobs::http_client(), config: Config::from_env() };
        let slot = Arc::new(Slot::default());
        let _held = slot.lock.clone().try_lock_owned().unwrap();
        // Running: every trigger is skipped.
        assert_eq!(start("sync_lotto", Trigger::Admin, &ctx, &slot), Start::Busy);
        assert_eq!(start("sync_lotto", Trigger::Schedule, &ctx, &slot), Start::Busy);
        // Waiting for the hourly retry: only an admin request cuts it short.
        slot.waiting.store(true, Ordering::SeqCst);
        assert_eq!(start("sync_lotto", Trigger::Schedule, &ctx, &slot), Start::Busy);
        let waiter = {
            let slot = slot.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => false,
                    _ = slot.wake.notified() => true,
                }
            })
        };
        assert_eq!(start("sync_lotto", Trigger::Admin, &ctx, &slot), Start::Woke);
        assert!(waiter.await.unwrap(), "the retry wait ends at once");
    }
}
