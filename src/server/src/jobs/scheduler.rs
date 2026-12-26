//! The `scheduler` process: runs the daily data jobs at 18:00 UTC
//! (03:00 KST), like the old cron entries, OpenDART disclosures hourly in
//! Korean business hours, interest rates and US market data also at 01:00
//! and 07:00 UTC (10:00 and 16:00 KST), and the exchange rate job at 03:00
//! and 07:00 UTC (12:00 and 16:00 KST) so rate pages show the day's rate.
//! GA4 / Search Console
//! analytics for the admin dashboard run with the daily jobs (청약 notices also
//! with the intraday ones), apartment rents at 15:00 UTC (00:00 KST) and
//! trades at 17:00 UTC (02:00 KST), the weekly apartment price index at
//! 06:00 UTC (15:00 KST, after the Thursday 14:00 release), investor deposits,
//! credit balances, stock indices and gold at 05:00 UTC (14:00 KST), 로또 results at
//! 12:00 and 14:00 UTC (21:00 and 23:00 KST, after the Saturday draw), world
//! currency figures at 22:00 UTC (07:00 KST), and new or changed sitemap URLs
//! go to IndexNow at 19:00 UTC (04:00 KST).
//!
//! What keeps one bad run from hurting the rest:
//! - a failed job is retried after 10 and 30 minutes, then hourly, until it
//!   succeeds ([`retry_delay`]);
//! - a run that hangs is cut off at its [`time_limit`], and a panic counts as
//!   a failure like any other (`monitor::run_recorded`);
//! - at most [`MAX_CONCURRENT`] jobs run at once, so 03:00 KST does not take
//!   the whole Raspberry Pi away from the web server;
//! - a job never runs twice at once, in this process or another
//!   (`lock::JobLock`);
//! - due times are found by looking at the clock every [`TICK`], so a clock
//!   that jumps (the Pi has no battery clock) does not skip runs;
//! - on SIGTERM, running jobs get [`DRAIN`] to finish; what is cut off or
//!   missed is caught up after the restart;
//! - if a background loop dies, the process exits and Docker restarts it.
//!
//! Every run is recorded in `scheduler_job_status`, and the host is sampled
//! every 5 minutes into `server_metric` (see `monitor.rs`, /admin/system/).
//! "지금 실행" requests from /admin/system/jobs/<job>/ are picked up from
//! `scheduler_job_request` every 10 seconds.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::sync::{Mutex, OwnedMutexGuard, Semaphore, oneshot};
use tokio::task::JoinSet;

use super::monitor::RunError;
use crate::config::Config;

const CATCH_UP_DELAY: Duration = Duration::from_secs(2 * 60);
/// Longest sleep between two looks at the clock.
const TICK: Duration = Duration::from_secs(30);
/// Jobs running at once. "지금 실행" is not held back by this.
pub const MAX_CONCURRENT: usize = 3;
/// Time running jobs get to finish on SIGTERM. Must stay below the
/// scheduler's `stop_grace_period` in docker-compose.yml.
const DRAIN: Duration = Duration::from_secs(20);
/// Wait before another try when a `sync-*` command is running the job.
const BUSY_DELAY: Duration = Duration::from_secs(5 * 60);
/// A job whose runs ended this many times in [`CRASH_WINDOW_HOURS`] because
/// the whole process died is not caught up again: it is probably what kills
/// the process (out of memory), and would do so in a loop.
const MAX_CRASHES: i64 = 3;
const CRASH_WINDOW_HOURS: i32 = 6;
/// How often the scheduler looks for "지금 실행" requests.
pub const REQUEST_POLL: Duration = Duration::from_secs(10);
/// A request still waiting after this long is dropped as stale (the
/// scheduler was down), so an old tap does not start a job hours later.
pub const REQUEST_EXPIRE_MINUTES: i64 = 60;
/// Message on runs and statuses cut off by a normal scheduler restart.
pub const INTERRUPTED: &str = "scheduler가 다시 시작되어 중단됨";
/// The same when the process died without closing them (crash, power loss).
pub const CRASHED: &str = "scheduler가 비정상 종료되어 중단됨";

/// Wait before the next try after `failures` failed runs in a row: soon at
/// first, since most outages are short, then hourly.
pub fn retry_delay(failures: i32) -> Duration {
    Duration::from_secs(
        60 * if failures <= 1 {
            10
        } else if failures == 2 {
            30
        } else {
            60
        },
    )
}

/// How [`retry_delay`] is described in the admin.
pub const RETRY_TEXT: &str = "10분, 30분 뒤에, 그다음부터는 1시간마다";

/// Longest a single run may take before it is stopped and counted as failed.
/// Far above the usual durations: this is for runs that hang.
pub fn time_limit(job: &str) -> Duration {
    Duration::from_secs(
        60 * match job {
            // Thousands of calls spaced 1.2 s apart; a backfill takes over an hour.
            "sync_apt_trades" | "sync_apt_rents" => 240,
            "sync_apt_complexes" => 120,
            _ => 60,
        },
    )
}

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
    JobInfo { name: "sync_exchange_rates", label: "환율 (한국수출입은행, 관세청)", group: "금융 시장" },
    JobInfo { name: "sync_interest_rates", label: "금리·외국인 자금 (ECOS)", group: "금융 시장" },
    JobInfo { name: "sync_stock_index", label: "코스피·코스닥 (금융위원회, 공공데이터포털)", group: "금융 시장" },
    JobInfo { name: "sync_market_data", label: "유가·미국 금리·경제지표 (미국 기관)", group: "금융 시장" },
    JobInfo {
        name: "sync_market_funds", label: "투자자예탁금·신용융자 (금융투자협회, 공공데이터포털)", group: "금융 시장"
    },
    JobInfo { name: "sync_gold_price", label: "금 시세 (KRX 금시장, 공공데이터포털)", group: "금융 시장" },
    JobInfo { name: "sync_macro_data", label: "거시지표·알림 (ECOS, EIA)", group: "금융 시장" },
    JobInfo { name: "sync_econ_results", label: "금융 일정 발표 결과 (한국은행, BLS, BEA, 연준)", group: "금융 시장" },
    JobInfo {
        name: "sync_world_data", label: "실질환율·세계 금리·집값·가계부채·통화선물 (BIS, CFTC)", group: "금융 시장"
    },
    JobInfo { name: "sync_disclosures", label: "공시 (OpenDART)", group: "공시·금융상품" },
    JobInfo { name: "sync_finance_calendar", label: "공모주 청약 일정 (OpenDART)", group: "공시·금융상품" },
    JobInfo { name: "sync_financial_products", label: "예금·적금·대출 상품 (금감원)", group: "공시·금융상품" },
    JobInfo { name: "sync_apt_subscriptions", label: "아파트 청약 (청약홈)", group: "부동산" },
    JobInfo { name: "sync_apt_trades", label: "아파트 실거래가 (국토교통부)", group: "부동산" },
    JobInfo { name: "sync_apt_rents", label: "아파트 전월세 실거래가 (국토교통부)", group: "부동산" },
    JobInfo { name: "sync_apt_complexes", label: "아파트 단지별 시세 집계 (매매·전월세 표에서)", group: "부동산" },
    JobInfo { name: "sync_price_index", label: "주간 아파트 가격지수 (한국부동산원)", group: "부동산" },
    JobInfo { name: "sync_lotto", label: "로또 당첨번호·당첨금 (동행복권)", group: "생활 정보" },
    JobInfo { name: "sync_releases", label: "incoming 새 버전 (GitHub 릴리스)", group: "사이트 운영" },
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
    "sync_analytics",
    "sync_apt_subscriptions",
    "sync_lotto",
    "sync_market_funds",
    "sync_gold_price",
    "sync_stock_index",
    "sync_econ_results",
];
const MORNING: &[&str] =
    &["sync_interest_rates", "sync_market_data", "sync_disclosures", "sync_apt_subscriptions", "sync_econ_results", "sync_releases"];
const AFTERNOON: &[&str] = &[
    "sync_exchange_rates",
    "sync_interest_rates",
    "sync_market_data",
    "sync_disclosures",
    "sync_apt_subscriptions",
    "sync_econ_results",
    "sync_releases",
];
/// 한국수출입은행 publishes the day's rates around 11:00 KST: read at 12:00,
/// and at 16:00 for days it is late.
const EXCHANGE_RATES: &[&str] = &["sync_disclosures", "sync_exchange_rates", "sync_releases"];
/// Outcomes of the finance calendar soon after they are out: Korean GDP
/// (08:00 KST) at 09:00, US reports (21:30 KST in the US summer, else 22:30)
/// at 22:00 and 23:00, the FOMC (03:00 or 04:00 KST) at 05:00. Without a new
/// event these runs only read the DB.
const ECON_RESULTS: &[&str] = &["sync_econ_results", "sync_releases"];
const DISCLOSURES_AND_RESULTS: &[&str] = &["sync_disclosures", "sync_econ_results", "sync_releases"];
const LOTTO_AND_RESULTS: &[&str] = &["sync_lotto", "sync_econ_results", "sync_releases"];
/// Apartment trades alone at 02:00 KST: thousands of calls, done before the
/// 03:00 KST daily jobs and the 04:30 KST backup.
const APT_TRADES: &[&str] = &["sync_apt_trades"];
/// Rents alone at 00:00 KST, done before the trades (same portal, own quota).
const APT_RENTS: &[&str] = &["sync_apt_rents"];
/// R-ONE publishes the weekly index on Thursdays at 14:00 KST; a daily run
/// after that is a handful of calls and picks up revisions.
const PRICE_INDEX: &[&str] = &["sync_disclosures", "sync_price_index", "sync_releases"];
/// 금융투자협회 figures, stock indices and KRX gold prices appear after 13:00 KST on the next business day; the
/// 03:00 KST daily run picks up days published late.
const MARKET_FUNDS: &[&str] = &["sync_disclosures", "sync_market_funds", "sync_gold_price", "sync_stock_index", "sync_releases"];
/// Releases of our own programs are one small request: every hour from 07:00
/// to 23:00 KST beside the other jobs, and at 05:00.
const DISCLOSURES: &[&str] = &["sync_disclosures", "sync_releases"];
/// World currency figures at 07:00 KST: the CFTC report comes out on Friday
/// afternoons in the US, 05:30 KST on Saturday at the latest.
const WORLD_DATA: &[&str] = &["sync_disclosures", "sync_world_data", "sync_releases"];
/// 아파트 단지 summaries alone at 06:00 KST: DB only, after the 00:00 KST
/// rents and 02:00 KST trades, away from the busy 03:00 KST daily jobs.
const APT_COMPLEXES: &[&str] = &["sync_apt_complexes"];
/// 로또 is drawn on Saturdays at 20:35 KST: look at 21:00 and 23:00 KST (and
/// with the 03:00 KST daily jobs, for prizes announced late). The schedule
/// has no weekdays, so it runs daily, but when no round or prize is missing
/// it only reads the DB and makes no request to 동행복권.
const LOTTO: &[&str] = &["sync_lotto", "sync_releases"];
/// An hour after the daily data jobs, so sitemap lastmod values are fresh.
const INDEXNOW: &[&str] = &["sync_indexnow"];
const SCHEDULE: &[(u32, &[&str])] = &[
    (0, DISCLOSURES_AND_RESULTS),
    (1, MORNING),
    (2, DISCLOSURES),
    (3, EXCHANGE_RATES),
    (4, DISCLOSURES),
    (5, MARKET_FUNDS),
    (6, PRICE_INDEX),
    (7, AFTERNOON),
    (8, DISCLOSURES),
    (9, DISCLOSURES),
    (10, DISCLOSURES),
    (11, DISCLOSURES),
    (12, LOTTO),
    (13, ECON_RESULTS),
    (14, LOTTO_AND_RESULTS),
    (15, APT_RENTS),
    (17, APT_TRADES),
    (18, DAILY),
    (19, INDEXNOW),
    (20, ECON_RESULTS),
    (21, APT_COMPLEXES),
    (22, WORLD_DATA),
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

/// The scheduled time `job` has missed for so long that something is wrong:
/// even a run that used its whole time limit would have finished by now.
pub fn overdue(job: &str, last_success: DateTime<Utc>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let grace = chrono::Duration::from_std(overdue_grace(job)).ok()?;
    last_due(job, now - grace).filter(|due| last_success < *due)
}

pub fn overdue_grace(job: &str) -> Duration {
    time_limit(job) + Duration::from_secs(60 * 60)
}

/// Jobs that came due after `after`, up to and including `upto`, each once,
/// in schedule order. Looks back one day at most.
pub fn due_between(after: DateTime<Utc>, upto: DateTime<Utc>) -> Vec<&'static str> {
    let after = after.max(upto - chrono::Duration::hours(24));
    let day = upto.date_naive();
    let mut times: Vec<(DateTime<Utc>, &'static [&'static str])> = SCHEDULE
        .iter()
        .flat_map(|(h, jobs)| [0, 1].map(|d| ((day - chrono::Duration::days(d)).and_hms_opt(*h, 0, 0).unwrap().and_utc(), *jobs)))
        .filter(|(t, _)| *t > after && *t <= upto)
        .collect();
    times.sort_by_key(|(t, _)| *t);
    let mut out = Vec::new();
    for name in times.into_iter().flat_map(|(_, jobs)| jobs.iter().copied()) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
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

#[cfg(test)]
fn jobs_at(hour: u32) -> &'static [&'static str] {
    SCHEDULE.iter().find(|(h, _)| *h == hour).map(|(_, jobs)| *jobs).unwrap_or(&[])
}

pub async fn run_job(name: &str, db: &sqlx::PgPool, http: &reqwest::Client, config: &Config) -> anyhow::Result<()> {
    let us_keys = || super::us_feeds::Keys { bea: &config.bea_api_key, eia: &config.eia_api_key };
    match name {
        "sync_finance_calendar" => super::dart_calendar::sync(db, http, &config.dart_api_key).await,
        "sync_exchange_rates" => {
            let keys = super::fx::Keys { kexim: &config.koreaexim_api_key, data_go_kr: &config.data_go_kr_api_key };
            super::fx::sync(db, http, &keys).await
        }
        "sync_interest_rates" => super::rates::sync(db, http, &config.ecos_api_key).await,
        "sync_market_data" => super::markets::sync(db, http, &us_keys()).await,
        "sync_stock_index" => super::stock_index::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_financial_products" => super::finlife::sync(db, http, &config.finlife_api_key).await,
        "sync_disclosures" => super::dart::sync(db, http, &config.dart_api_key).await,
        "sync_analytics" => super::analytics::sync(db, config, super::analytics::DAILY_DAYS).await,
        "sync_indexnow" => super::indexnow::sync(db, http, config).await,
        "sync_apt_subscriptions" => super::applyhome::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_apt_trades" => super::apt_trade::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_apt_rents" => super::apt_rent::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_apt_complexes" => super::apt_complex::sync(db).await,
        "sync_market_funds" => super::market_funds::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_gold_price" => super::gold::sync(db, http, &config.data_go_kr_api_key).await,
        "sync_price_index" => super::price_index::sync(db, http, &config.reb_api_key).await,
        "sync_lotto" => super::lotto::sync(db, http).await,
        "sync_releases" => super::releases::sync(db, http).await,
        "sync_world_data" => super::world::sync(db, http).await,
        "sync_econ_results" => {
            let keys = super::econ_results::Keys { ecos: &config.ecos_api_key, bea: &config.bea_api_key };
            super::econ_results::sync(db, http, &keys, Utc::now()).await
        }
        "sync_macro_data" => {
            let keys = super::macro_data::Keys { ecos: &config.ecos_api_key, us: us_keys(), discord: &config.discord_webhook_url };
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
    config: Arc<Config>,
    /// Permits for [`MAX_CONCURRENT`].
    gate: Arc<Semaphore>,
    /// Set on shutdown: no run starts after this.
    stopping: Arc<AtomicBool>,
    /// Runs in progress.
    active: Arc<AtomicUsize>,
}

impl Ctx {
    fn new(db: sqlx::PgPool, config: Config) -> Ctx {
        Ctx {
            db,
            http: super::http_client(),
            config: Arc::new(config),
            gate: Arc::new(Semaphore::new(MAX_CONCURRENT)),
            stopping: Arc::default(),
            active: Arc::default(),
        }
    }
}

/// Counts a run in `Ctx::active` for as long as it lives.
struct Active(Arc<AtomicUsize>);

impl Active {
    fn new(count: &Arc<AtomicUsize>) -> Active {
        count.fetch_add(1, Ordering::SeqCst);
        Active(count.clone())
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// One job's run state: held while the job runs or waits for its retry, so
/// the same job never runs twice at once.
#[derive(Default)]
struct Slot {
    lock: Arc<Mutex<()>>,
    /// Present while the job waits for its retry; sending ends the wait.
    waiter: std::sync::Mutex<Option<oneshot::Sender<Trigger>>>,
}

impl Slot {
    fn waiter(&self) -> std::sync::MutexGuard<'_, Option<oneshot::Sender<Trigger>>> {
        self.waiter.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wait for the next try, or until [`Slot::wake`]; returns why it runs.
    async fn wait(&self, delay: Duration) -> Trigger {
        let (sender, receiver) = oneshot::channel();
        *self.waiter() = Some(sender);
        let trigger = tokio::select! {
            _ = tokio::time::sleep(delay) => Trigger::Retry,
            woken = receiver => woken.unwrap_or(Trigger::Retry),
        };
        self.waiter().take();
        trigger
    }

    /// End a wait now. False when the job is not waiting.
    fn wake(&self, trigger: Trigger) -> bool {
        self.waiter().take().is_some_and(|sender| sender.send(trigger).is_ok())
    }
}

type Slots = Arc<Vec<(&'static str, Arc<Slot>)>>;

/// What happened to a start request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Started,
    /// The job was waiting for its retry and runs now instead.
    Woke,
    /// Already running: skipped.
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

/// Start `name` unless it is already running. A scheduled time or an admin
/// request also cuts short a pending retry, so a job runs on time after a
/// failure and can be re-run right after its cause is fixed.
fn start(name: &'static str, trigger: Trigger, ctx: &Ctx, slot: &Arc<Slot>) -> Start {
    match slot.lock.clone().try_lock_owned() {
        Ok(guard) => {
            tokio::spawn(run_with_retry(name, trigger, ctx.clone(), slot.clone(), guard));
            Start::Started
        }
        Err(_) if matches!(trigger, Trigger::Admin | Trigger::Schedule) && slot.wake(trigger) => Start::Woke,
        Err(_) => {
            tracing::info!("{name} is already running; skipping.");
            Start::Busy
        }
    }
}

/// Run until success, waiting [`retry_delay`] between attempts.
async fn run_with_retry(name: &'static str, trigger: Trigger, ctx: Ctx, slot: Arc<Slot>, guard: OwnedMutexGuard<()>) {
    let _guard = guard;
    let mut trigger = trigger;
    let mut attempts = 0;
    loop {
        // Waits its turn while other jobs run; a tap in the admin does not.
        let permit = match trigger {
            Trigger::Admin => None,
            _ => ctx.gate.clone().acquire_owned().await.ok(),
        };
        let active = Active::new(&ctx.active);
        if ctx.stopping.load(Ordering::SeqCst) {
            return;
        }
        tracing::info!("Running {name} ({}).", trigger.as_str());
        let result = super::monitor::run_recorded(name, trigger, &ctx.db, &ctx.http, &ctx.config).await;
        drop((active, permit));
        let delay = match result {
            Ok(()) => {
                tracing::info!("{name} completed.");
                return;
            }
            Err(RunError::Busy) => {
                tracing::info!("{name} is being run by another process; looking again in {} minutes.", BUSY_DELAY.as_secs() / 60);
                BUSY_DELAY
            }
            Err(RunError::Failed { message, failures }) => {
                attempts += 1;
                let delay = retry_delay(failures.unwrap_or(attempts));
                tracing::error!("{name} failed: {message}; retrying in {} minutes.", delay.as_secs() / 60);
                delay
            }
        };
        trigger = slot.wait(delay).await;
    }
}

/// Close the records of runs that a restart cut off, so the admin shows them
/// as interrupted at once instead of "running" until the stall timeout.
/// Called with [`INTERRUPTED`] on shutdown and with [`CRASHED`] at startup
/// for what a dead process left open. A manual `sync-*` run is a separate
/// process and is left alone.
pub async fn close_interrupted(db: &sqlx::PgPool, message: &str) -> sqlx::Result<u64> {
    let closed = sqlx::query(
        "UPDATE scheduler_job_status s SET last_finished_at = now(), message = $1
         WHERE s.ok IS NULL AND (s.last_finished_at IS NULL OR s.last_finished_at < s.last_started_at)
           AND NOT EXISTS (SELECT 1 FROM scheduler_job_run r
                           WHERE r.job = s.job AND r.started_at = s.last_started_at AND r.trigger = 'manual')",
    )
    .bind(message)
    .execute(db)
    .await?
    .rows_affected();
    sqlx::query("UPDATE scheduler_job_run SET finished_at = now(), message = $1 WHERE finished_at IS NULL AND trigger <> 'manual'")
        .bind(message)
        .execute(db)
        .await?;
    Ok(closed)
}

/// Scheduled runs to make up for after a start: [`missed`] jobs, without
/// those that keep taking the process down with them (see [`MAX_CRASHES`]).
pub async fn catch_up_jobs(db: &sqlx::PgPool, now: DateTime<Utc>) -> sqlx::Result<Vec<&'static str>> {
    let rows: Vec<(String, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT job, last_success_at FROM scheduler_job_status").fetch_all(db).await?;
    let crashing: Vec<(String,)> = sqlx::query_as(
        "SELECT job FROM scheduler_job_run WHERE ok IS NULL AND message = $1 AND started_at > now() - make_interval(hours => $2)
         GROUP BY job HAVING count(*) >= $3",
    )
    .bind(CRASHED)
    .bind(CRASH_WINDOW_HOURS)
    .bind(MAX_CRASHES)
    .fetch_all(db)
    .await?;
    let mut jobs = missed(now, &rows);
    jobs.retain(|name| {
        let skip = crashing.iter().any(|(job,)| job == name);
        if skip {
            tracing::error!(
                "Not catching up on {name}: the scheduler died {MAX_CRASHES} times while running it. Next try at its usual time."
            );
        }
        !skip
    });
    Ok(jobs)
}

async fn catch_up(ctx: Ctx, slots: Slots) {
    tokio::time::sleep(CATCH_UP_DELAY).await;
    for attempt in 1..=5 {
        match catch_up_jobs(&ctx.db, Utc::now()).await {
            Ok(jobs) => {
                for name in jobs {
                    tracing::info!("Catching up on {name} (missed while the scheduler was down).");
                    start_named(name, Trigger::CatchUp, &ctx, &slots);
                }
                return;
            }
            Err(e) => {
                tracing::warn!("could not look for missed runs (try {attempt}): {e}");
                tokio::time::sleep(TICK).await;
            }
        }
    }
}

fn start_named(name: &str, trigger: Trigger, ctx: &Ctx, slots: &Slots) -> Option<Start> {
    let (name, slot) = slots.iter().find(|(n, _)| *n == name)?;
    Some(start(name, trigger, ctx, slot))
}

/// Pending "지금 실행" requests, marked as picked: (id, job, still fresh).
async fn take_requests(db: &sqlx::PgPool) -> anyhow::Result<Vec<(i64, String, bool)>> {
    let query = sqlx::query_as(
        "UPDATE scheduler_job_request
            SET picked_at = now(), outcome = CASE WHEN requested_at < now() - make_interval(mins => $1) THEN 'expired' END
          WHERE picked_at IS NULL
         RETURNING id, job, outcome IS NULL",
    )
    .bind(REQUEST_EXPIRE_MINUTES as i32)
    .fetch_all(db);
    Ok(tokio::time::timeout(super::monitor::DB_TIMEOUT, query).await??)
}

async fn serve_requests(ctx: Ctx, slots: Slots) {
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
                tracing::info!("Dropped a stale run request for {job}.");
                continue;
            }
            tracing::info!("Run of {job} requested from the admin.");
            let outcome = start_named(&job, Trigger::Admin, &ctx, &slots).map_or("unknown", Start::as_str);
            let _ =
                sqlx::query("UPDATE scheduler_job_request SET outcome = $2 WHERE id = $1").bind(id).bind(outcome).execute(&ctx.db).await;
        }
    }
}

/// Start jobs as they come due. Compares the clock with the last look
/// instead of sleeping until the next run: a sleep does not notice that NTP
/// moved the clock (after a power cut the Pi boots with an old time), and
/// would start that run late and skip the ones in between.
async fn run_schedule(ctx: Ctx, slots: Slots) {
    let mut seen = Utc::now();
    let mut announced = None;
    loop {
        let now = Utc::now();
        if now < seen - chrono::Duration::hours(1) {
            tracing::warn!("The clock moved back from {seen} to {now}.");
            seen = now;
        }
        for name in due_between(seen, now) {
            start_named(name, Trigger::Schedule, &ctx, &slots);
        }
        seen = seen.max(now);
        let next = next_run_after(now);
        if announced != Some(next) {
            tracing::info!("Next data sync at {next} ({:?}).", due_between(next - chrono::Duration::seconds(1), next));
            announced = Some(next);
        }
        tokio::time::sleep((next - now).to_std().unwrap_or(TICK).min(TICK)).await;
    }
}

/// Run the scheduler until `shutdown` resolves, then let running jobs
/// finish for up to [`DRAIN`]. An error means a loop died: the caller exits
/// and Docker starts the process again.
pub async fn run(db: sqlx::PgPool, config: Config, shutdown: impl Future<Output = ()>) -> anyhow::Result<()> {
    match close_interrupted(&db, CRASHED).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!("{n} job run(s) were cut off when the scheduler last died."),
        Err(e) => tracing::warn!("could not close interrupted runs: {e}"),
    }
    let ctx = Ctx::new(db.clone(), config.clone());
    // Every registered job, scheduled or not, so admin requests reach them all.
    let slots: Slots = Arc::new(JOBS.iter().map(|j| (j.name, Arc::new(Slot::default()))).collect());
    let mut loops = JoinSet::new();
    loops.spawn(super::monitor::sample_forever(db.clone(), config));
    loops.spawn(serve_requests(ctx.clone(), slots.clone()));
    loops.spawn(run_schedule(ctx.clone(), slots.clone()));
    loops.spawn(super::notices::send_forever(db.clone(), ctx.http.clone(), ctx.config.clone()));
    // Pauses first, so a deploy can finish restarting the other containers.
    let catching_up = tokio::spawn(catch_up(ctx.clone(), slots));
    let died = tokio::select! {
        _ = shutdown => None,
        ended = loops.join_next() => Some(ended),
    };
    catching_up.abort();
    loops.abort_all();
    drain(&ctx, DRAIN).await;
    match died {
        None => Ok(()),
        Some(ended) => anyhow::bail!("a scheduler loop ended: {ended:?}"),
    }
}

/// Let running jobs finish, start no new ones, and close what is left.
async fn drain(ctx: &Ctx, limit: Duration) {
    ctx.stopping.store(true, Ordering::SeqCst);
    let deadline = tokio::time::Instant::now() + limit;
    while ctx.active.load(Ordering::SeqCst) > 0 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let closing = tokio::time::timeout(Duration::from_secs(5), close_interrupted(&ctx.db, INTERRUPTED)).await;
    if let Ok(Ok(n)) = closing
        && n > 0
    {
        tracing::info!("{n} job run(s) cut off by the restart; missed scheduled runs are made up for afterwards.");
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
        assert_eq!(next_run_after(t("2026-12-06T12:00:00Z")), t("2026-12-06T13:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T14:00:00Z")), t("2026-12-06T15:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T15:00:00Z")), t("2026-12-06T17:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T17:00:00Z")), t("2026-12-06T18:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T18:00:00Z")), t("2026-12-06T19:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T19:00:00Z")), t("2026-12-06T20:00:00Z"));
        assert_eq!(next_run_after(t("2026-12-06T23:30:00Z")), t("2026-12-07T00:00:00Z"));
        assert_eq!(jobs_at(18).len(), 13);
        assert_eq!(hours_of("sync_econ_results"), [0, 1, 7, 13, 14, 18, 20]);
        assert_eq!(hours_of("sync_market_funds"), [5, 18]);
        assert_eq!(hours_of("sync_gold_price"), [5, 18]);
        assert_eq!(hours_of("sync_stock_index"), [5, 18]);
        assert_eq!(hours_of("sync_exchange_rates"), [3, 7, 18]);
        assert_eq!(jobs_at(12), ["sync_lotto", "sync_releases"]);
        assert_eq!(hours_of("sync_releases"), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 20, 22, 23]);
        assert_eq!(hours_of("sync_lotto"), [12, 14, 18]);
        assert_eq!(jobs_at(21), ["sync_apt_complexes"]);
        assert_eq!(jobs_at(17), ["sync_apt_trades"]);
        assert_eq!(
            jobs_at(1),
            ["sync_interest_rates", "sync_market_data", "sync_disclosures", "sync_apt_subscriptions", "sync_econ_results", "sync_releases"]
        );
        assert_eq!(jobs_at(5), ["sync_disclosures", "sync_market_funds", "sync_gold_price", "sync_stock_index", "sync_releases"]);
        assert_eq!(jobs_at(3), ["sync_disclosures", "sync_exchange_rates", "sync_releases"]);
        assert_eq!(jobs_at(15), ["sync_apt_rents"]);
        assert_eq!(jobs_at(6), ["sync_disclosures", "sync_price_index", "sync_releases"]);
        assert!(jobs_at(16).is_empty());
        assert_eq!(all_jobs().len(), 21);
        assert_eq!(hours_of("sync_world_data"), [22]);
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
        assert_eq!(last_due("sync_exchange_rates", t("2026-12-07T05:00:00Z")), Some(t("2026-12-07T03:00:00Z")));
        let now = t("2026-12-07T18:20:00Z");
        let rows = vec![
            // Restarted during the 18:00 run: last success was yesterday.
            ("sync_analytics".to_string(), Some(t("2026-12-06T18:00:08Z"))),
            ("sync_indexnow".to_string(), Some(t("2026-12-06T19:00:10Z"))),
            ("sync_disclosures".to_string(), Some(t("2026-12-07T11:00:01Z"))),
            ("sync_gold_price".to_string(), None),
        ];
        assert_eq!(missed(now, &rows), ["sync_analytics", "sync_gold_price"]);
    }

    #[test]
    fn starts_every_job_that_came_due() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        assert_eq!(due_between(t("2026-12-07T16:59:30Z"), t("2026-12-07T17:00:00Z")), ["sync_apt_trades"]);
        assert!(due_between(t("2026-12-07T17:00:00Z"), t("2026-12-07T17:00:30Z")).is_empty(), "not twice");
        assert!(due_between(t("2026-12-07T17:00:30Z"), t("2026-12-07T17:00:00Z")).is_empty(), "clock moved back a little");
        // The clock jumped from 13:30 to 17:10 (NTP after a power cut).
        let late = due_between(t("2026-12-07T13:30:00Z"), t("2026-12-07T17:10:00Z"));
        assert_eq!(late, ["sync_lotto", "sync_econ_results", "sync_releases", "sync_apt_rents", "sync_apt_trades"]);
        assert_eq!(
            due_between(t("2026-12-06T23:59:50Z"), t("2026-12-07T00:00:01Z")),
            ["sync_disclosures", "sync_econ_results", "sync_releases"]
        );
        // Months behind: each job once.
        assert_eq!(due_between(t("2026-09-01T00:00:00Z"), t("2026-12-07T17:10:00Z")).len(), all_jobs().len());
    }

    #[test]
    fn retries_soon_then_hourly_and_flags_late_jobs() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        assert_eq!([1, 2, 3, 40].map(|n| retry_delay(n).as_secs() / 60), [10, 30, 60, 60]);
        let last = t("2026-12-07T03:00:09Z");
        assert_eq!(overdue("sync_exchange_rates", last, t("2026-12-07T08:59:00Z")), None);
        assert_eq!(overdue("sync_exchange_rates", last, t("2026-12-07T09:01:00Z")), Some(t("2026-12-07T07:00:00Z")));
        assert_eq!(overdue("sync_exchange_rates", t("2026-12-07T07:00:09Z"), t("2026-12-07T17:59:00Z")), None);
        for job in all_jobs() {
            let day = Duration::from_secs(86400);
            assert!(overdue_grace(job) < day, "{job}: a missed run is noticed before the next day's");
        }
        assert!(DRAIN < Duration::from_secs(30), "stop_grace_period in docker-compose.yml");
    }

    fn ctx() -> Ctx {
        let db = sqlx::postgres::PgPoolOptions::new().connect_lazy("postgres://localhost/unused").unwrap();
        Ctx::new(db, Config::from_env())
    }

    #[tokio::test]
    async fn schedule_and_admin_end_a_retry_wait_but_not_a_run() {
        let ctx = ctx();
        let slot = Arc::new(Slot::default());
        let _held = slot.lock.clone().try_lock_owned().unwrap();
        // Running: every trigger is skipped.
        for trigger in [Trigger::Admin, Trigger::Schedule, Trigger::CatchUp] {
            assert_eq!(start("sync_lotto", trigger, &ctx, &slot), Start::Busy);
        }
        for trigger in [Trigger::Admin, Trigger::Schedule] {
            let waiting = tokio::spawn({
                let slot = slot.clone();
                async move { slot.wait(Duration::from_secs(60)).await }
            });
            while slot.waiter().is_none() {
                tokio::task::yield_now().await;
            }
            assert_eq!(start("sync_lotto", Trigger::CatchUp, &ctx, &slot), Start::Busy);
            assert_eq!(start("sync_lotto", trigger, &ctx, &slot), Start::Woke);
            assert_eq!(waiting.await.unwrap(), trigger, "the wait ends at once");
            assert_eq!(start("sync_lotto", trigger, &ctx, &slot), Start::Busy, "running again");
        }
        assert_eq!(slot.wait(Duration::from_millis(1)).await, Trigger::Retry);
        assert!(!slot.wake(Trigger::Admin), "the wait is over");
    }

    #[tokio::test]
    async fn no_job_starts_while_stopping() {
        let ctx = ctx();
        ctx.stopping.store(true, Ordering::SeqCst);
        let slot = Arc::new(Slot::default());
        assert_eq!(start("sync_lotto", Trigger::Schedule, &ctx, &slot), Start::Started);
        // The task ends without running anything and frees the slot.
        drop(tokio::time::timeout(Duration::from_secs(5), slot.lock.lock()).await.unwrap());
        assert_eq!(ctx.active.load(Ordering::SeqCst), 0);
    }
}
