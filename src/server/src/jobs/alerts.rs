//! Discord alerts for server problems. The scheduler checks the host every
//! 5 minutes after its sample (temperature, memory, swap, disk, load,
//! failing jobs, data that stopped updating, web and nginx reachability,
//! HTTPS certificate); the web
//! process watches the scheduler's samples so a stopped scheduler is also
//! reported. Each problem is posted once when it starts, again every
//! `REMIND_HOURS` while it lasts (late data once a day), and once when it is
//! resolved. Open problems
//! live in `server_alert`, so restarts and deploys do not repeat messages.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, Utc};

use super::{monitor, scheduler};
use crate::config::Config;
use crate::freshness;
use crate::sysinfo::{self, duration_ko};

pub const REMIND_HOURS: i64 = 6;
/// Late data waits on its source for days, so it is repeated once a day.
pub const DATA_REMIND_HOURS: i64 = 24;
/// Alert keys of late data: "data:<freshness group>".
const DATA_KEY: &str = "data:";

fn remind_hours(key: &str) -> i64 {
    if key.starts_with(DATA_KEY) { DATA_REMIND_HOURS } else { REMIND_HOURS }
}

/// (what, raise at, clear below, unit). Averages over the last 15 minutes
/// so one busy moment does not alert; a raised alert clears only below
/// the lower value, so it does not flap around the line.
pub const TEMP: (f64, f64) = (80.0, 75.0);
pub const MEMORY: (f64, f64) = (90.0, 85.0);
pub const SWAP: (f64, f64) = (80.0, 70.0);
pub const DISK: (f64, f64) = (90.0, 88.0);
/// 5-minute load per core.
pub const LOAD: (f64, f64) = (2.0, 1.5);
/// Days left on the HTTPS certificate (certbot renews at 30).
pub const TLS_DAYS: (i64, i64) = (14, 20);
/// Failed runs in a row before a job alerts: the first try and the retries
/// after 10 and 30 minutes, so an outage under about 40 minutes stays quiet.
pub const JOB_FAILURES: i32 = 3;
/// Failed checks in a row before web / nginx alert (a deploy restarts them).
pub const DOWN_CHECKS: u32 = 2;
/// Minutes without a scheduler sample before the web process alerts.
pub const SCHEDULER_SILENT_MINUTES: i64 = 20;

const WEB: &str = "http://web:8000/robots.txt";
const NGINX_TLS: &str = "nginx:443";

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub title: String,
    pub detail: String,
}

fn finding(title: &str, detail: String) -> Option<Finding> {
    Some(Finding { title: title.to_string(), detail })
}

/// Raised while `value` is at or above `raise`; once raised, until it drops
/// below `clear`.
pub fn over(value: f64, (raise, clear): (f64, f64), active: bool) -> bool {
    if active { value >= clear } else { value >= raise }
}

/// One check result: the problem, or None when that check is fine. Checks
/// that could not run are left out, so they keep their current state.
pub type Outcome = (String, Option<Finding>);

/// (key or title, detail or title, started, last sent) from `server_alert`.
pub type AlertRow = (String, String, DateTime<Utc>, Option<DateTime<Utc>>);

/// An alert in `server_alert`.
#[derive(Clone, Debug)]
pub struct Open {
    pub title: String,
    pub started: DateTime<Utc>,
    pub sent: Option<DateTime<Utc>>,
}

/// What to post for one round of outcomes against the open alerts.
pub fn plan(outcomes: &[Outcome], open: &HashMap<String, Open>, now: DateTime<Utc>) -> Plan {
    let mut plan = Plan::default();
    for (key, found) in outcomes {
        match (found, open.get(key)) {
            (Some(f), None) | (Some(f), Some(Open { sent: None, .. })) => {
                plan.lines.push(format!("🔴 {}: {}", f.title, f.detail));
                plan.send.push(key.clone());
            }
            (Some(f), Some(Open { started, sent: Some(sent), .. })) => {
                if (now - *sent).num_minutes() >= remind_hours(key) * 60 {
                    let long = duration_ko((now - *started).num_seconds().max(0) as u64);
                    plan.lines.push(format!("🟠 계속 {}: {} ({long}째)", f.title, f.detail));
                    plan.send.push(key.clone());
                } else {
                    plan.keep.push(key.clone());
                }
            }
            (None, Some(Open { title, started, sent })) => {
                if sent.is_some() {
                    let long = duration_ko((now - *started).num_seconds().max(0) as u64);
                    plan.lines.push(format!("✅ 해결 {title} ({long} 만에)"));
                }
                plan.resolved.push(key.clone());
            }
            (None, None) => {}
        }
    }
    plan
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub lines: Vec<String>,
    /// Keys whose message goes out now (new, unsent or reminder).
    pub send: Vec<String>,
    /// Open keys still failing without a message this round.
    pub keep: Vec<String>,
    pub resolved: Vec<String>,
}

pub async fn post(http: &reqwest::Client, webhook: &str, site_url: &str, lines: &[String]) -> Result<(), String> {
    let host = monitor::site_host(site_url);
    let mut content = format!("**[{host} 서버]**\n{}\n상세: {site_url}/admin/system/", lines.join("\n"));
    if content.chars().count() > 1900 {
        content = crate::util::truncate_chars(&content, 1900);
    }
    send(http, webhook, &content).await
}

/// Post `content` (at most 2000 characters) to a Discord webhook, without
/// notifying anyone named in it.
pub async fn send(http: &reqwest::Client, webhook: &str, content: &str) -> Result<(), String> {
    if webhook.is_empty() {
        return Err("Discord 웹훅이 설정되지 않았습니다.".into());
    }
    let response = http
        .post(webhook)
        .json(&serde_json::json!({"content": content, "allowed_mentions": {"parse": []}}))
        .send()
        .await
        .map_err(|e| format!("Discord webhook request failed: {}", super::describe_error(e)))?;
    if !response.status().is_success() {
        return Err(format!("Discord returned HTTP {}.", response.status().as_u16()));
    }
    Ok(())
}

/// Compare `outcomes` with the open alerts, post what changed to Discord in
/// one message and store the new state.
pub async fn apply(db: &sqlx::PgPool, http: &reqwest::Client, config: &Config, outcomes: &[Outcome]) -> anyhow::Result<()> {
    if outcomes.is_empty() {
        return Ok(());
    }
    let keys: Vec<String> = outcomes.iter().map(|(k, _)| k.clone()).collect();
    let rows: Vec<AlertRow> = sqlx::query_as("SELECT key, title, started_at, last_sent_at FROM server_alert WHERE key = ANY($1)")
        .bind(&keys)
        .fetch_all(db)
        .await?;
    let open: HashMap<String, Open> = rows.into_iter().map(|(key, title, started, sent)| (key, Open { title, started, sent })).collect();
    let now = Utc::now();
    let plan = plan(outcomes, &open, now);
    let sent = if plan.lines.is_empty() {
        false
    } else {
        match post(http, &config.server_alert_webhook_url, &config.site_url, &plan.lines).await {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("server alert not sent: {e}");
                false
            }
        }
    };
    for (key, found) in outcomes {
        let Some(f) = found else { continue };
        let sending = plan.send.contains(key);
        sqlx::query(
            "INSERT INTO server_alert (key, title, detail, started_at, last_sent_at) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (key) DO UPDATE SET title = $2, detail = $3,
                 last_sent_at = CASE WHEN $6 THEN $5 ELSE server_alert.last_sent_at END",
        )
        .bind(key)
        .bind(&f.title)
        .bind(&f.detail)
        .bind(now)
        .bind(if sending && sent { Some(now) } else { None })
        .bind(sending && sent)
        .execute(db)
        .await?;
    }
    if !plan.resolved.is_empty() {
        sqlx::query("DELETE FROM server_alert WHERE key = ANY($1)").bind(&plan.resolved).execute(db).await?;
    }
    Ok(())
}

/// In-memory state of the scheduler's checks between rounds.
#[derive(Default)]
pub struct Checker {
    failures: HashMap<&'static str, u32>,
    tls_checked: Option<Instant>,
    /// First round: a job is only called late once the scheduler has been
    /// up long enough to catch up on it.
    started: Option<Instant>,
}

/// Alert outcome of one job. Failing and late are one alert: a job that
/// fails is not reported a second time for being late.
pub fn job_outcome(
    job: &str,
    ok: Option<bool>,
    failures: i32,
    message: &str,
    last_success: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    uptime: Duration,
) -> Option<Outcome> {
    let key = format!("job:{job}");
    let Some(info) = scheduler::info(job) else {
        // No longer a job: nothing will ever clear its last failure.
        return Some((key, None));
    };
    if ok == Some(false) {
        return (failures >= JOB_FAILURES).then(|| {
            let detail = format!("{failures}회 연속 실패: {}", crate::util::truncate_chars(message, 200));
            (key, finding(&format!("수집 작업 실패 {job}"), detail))
        });
    }
    if let Some(due) = last_success.and_then(|at| scheduler::overdue(job, at, now)) {
        return (uptime >= scheduler::overdue_grace(job)).then(|| {
            let due = due.with_timezone(&chrono_tz::Asia::Seoul).format("%m-%d %H:%M");
            (key, finding(&format!("수집 작업 지연 {job}"), format!("{} {due} 실행이 아직 끝나지 않음", info.label)))
        });
    }
    (ok == Some(true)).then_some((key, None))
}

/// Alerts for data that stopped updating although its job succeeds: one per
/// group of [`freshness::GROUPS`]. `latest` is the date of each metric's
/// newest value; `job_ok` says whether a job's last run succeeded. A group is
/// left undecided while its job is failing or running (the job's own alert
/// speaks) or before its first value.
pub fn data_outcomes(latest: &[(String, NaiveDate)], job_ok: impl Fn(&str) -> bool, today: NaiveDate) -> Vec<Outcome> {
    let mut out = Vec::new();
    for group in freshness::GROUPS {
        let values: Vec<&(String, NaiveDate)> = latest.iter().filter(|(m, _)| group.metrics.contains(&m.as_str())).collect();
        if values.is_empty() || !job_ok(group.job) {
            continue;
        }
        let late: Vec<&&(String, NaiveDate)> = values.iter().filter(|(_, last)| group.is_late(*last, today)).collect();
        let found = late.iter().min_by_key(|(_, last)| *last).and_then(|(metric, last)| {
            let others = if late.len() > 1 { format!(" 외 {}개", late.len() - 1) } else { String::new() };
            finding(
                &format!("데이터 갱신 지연 {}", group.name),
                format!(
                    "{metric}{others}, {}. {} 작업은 성공했지만 새 값이 없으니 원본 기관의 발표를 확인하세요",
                    group.describe(*last, today),
                    group.job
                ),
            )
        });
        out.push((format!("{DATA_KEY}{}", group.key), found));
    }
    out
}

impl Checker {
    /// Count a failed probe; the outcome is only decided after
    /// `DOWN_CHECKS` failures in a row, or on success.
    fn probe(&mut self, key: &'static str, title: &str, result: Result<(), String>) -> Option<Outcome> {
        let count = self.failures.entry(key).or_insert(0);
        match result {
            Ok(()) => {
                *count = 0;
                Some((key.to_string(), None))
            }
            Err(e) => {
                *count += 1;
                (*count >= DOWN_CHECKS).then(|| (key.to_string(), finding(title, format!("{e} ({}회 연속)", count))))
            }
        }
    }
}

type Averages = (Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>, i64);

/// Everything the scheduler checks every 5 minutes.
pub async fn scheduler_outcomes(
    db: &sqlx::PgPool,
    http: &reqwest::Client,
    config: &Config,
    checker: &mut Checker,
) -> anyhow::Result<Vec<Outcome>> {
    let open: Vec<(String,)> = sqlx::query_as("SELECT key FROM server_alert").fetch_all(db).await?;
    let active = |key: &str| open.iter().any(|(k,)| k == key);
    let mut out: Vec<Outcome> = Vec::new();

    let (temp, mem, swap, load5, disk, n): Averages = sqlx::query_as(
        "SELECT avg(temp_c)::float8, avg(mem_used::float8 / nullif(mem_total, 0) * 100)::float8,
                avg(swap_used::float8 / nullif(swap_total, 0) * 100)::float8, avg(load5)::float8,
                (array_agg(disk_used::float8 / nullif(disk_total, 0) * 100 ORDER BY taken_at DESC))[1], count(*)
         FROM server_metric WHERE taken_at > now() - interval '16 minutes'",
    )
    .fetch_one(db)
    .await?;
    if n >= 2 {
        let cores = sysinfo::host_info().cores as f64;
        let mut metric = |key: &str, title: &str, value: Option<f64>, limits: (f64, f64), text: &dyn Fn(f64) -> String| {
            if let Some(v) = value {
                out.push((key.to_string(), if over(v, limits, active(key)) { finding(title, text(v)) } else { None }));
            }
        };
        metric("temp", "SoC 온도 높음", temp, TEMP, &|v| format!("15분 평균 {v:.1}°C (기준 {:.0}°C, 80°C부터 속도 저하)", TEMP.0));
        metric("memory", "메모리 부족", mem, MEMORY, &|v| format!("15분 평균 {v:.0}% 사용 (기준 {:.0}%)", MEMORY.0));
        metric("swap", "스왑 과다 사용", swap, SWAP, &|v| format!("15분 평균 {v:.0}% 사용 (기준 {:.0}%)", SWAP.0));
        metric("disk", "디스크 공간 부족", disk, DISK, &|v| format!("{v:.0}% 사용 (기준 {:.0}%)", DISK.0));
        metric("load", "CPU 부하 높음", load5.map(|l| l / cores), LOAD, &|v| {
            format!("코어당 5분 부하 {v:.2} (코어 {cores:.0}개, 기준 {:.1})", LOAD.0)
        });
    }
    // Under-voltage is shown on /admin/system/ only, not alerted (Jo's choice).

    let uptime = checker.started.get_or_insert_with(Instant::now).elapsed();
    let now = Utc::now();
    let jobs: Vec<(String, Option<bool>, i32, String, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT job, ok, failures, message, last_success_at FROM scheduler_job_status").fetch_all(db).await?;
    out.extend(
        jobs.iter().filter_map(|(job, ok, failures, message, success)| job_outcome(job, *ok, *failures, message, *success, now, uptime)),
    );

    let job_ok = |job: &str| jobs.iter().any(|(name, ok, ..)| name == job && *ok == Some(true));
    out.extend(data_outcomes(&freshness::latest(db).await?, job_ok, crate::util::today_kst()));

    let web = match http.get(WEB).timeout(Duration::from_secs(10)).send().await {
        Ok(r) if r.status().is_success() => Ok(()),
        Ok(r) => Err(format!("HTTP {} 응답", r.status().as_u16())),
        Err(_) => Err("응답 없음".to_string()),
    };
    out.extend(checker.probe("web", "웹 서버 응답 없음", web));
    let nginx = monitor::reach(NGINX_TLS).await.map(|_| ());
    out.extend(checker.probe("nginx", "Nginx 연결 실패", nginx));

    if checker.tls_checked.is_none_or(|t| t.elapsed() >= Duration::from_secs(3600)) {
        checker.tls_checked = Some(Instant::now());
        if let Ok((days, date)) = monitor::tls_check(NGINX_TLS, &config.site_url).await {
            let raise = if active("tls") { days < TLS_DAYS.1 as i32 } else { days < TLS_DAYS.0 as i32 };
            out.push((
                "tls".into(),
                raise.then(|| Finding {
                    title: "HTTPS 인증서 만료 임박".into(),
                    detail: format!("{days}일 남음 ({date} 만료), certbot 갱신 확인 필요"),
                }),
            ));
        }
    }
    Ok(out)
}

/// One scheduler round, after the 5-minute sample.
pub async fn scheduler_round(db: &sqlx::PgPool, http: &reqwest::Client, config: &Config, checker: &mut Checker) {
    let result = async {
        let outcomes = scheduler_outcomes(db, http, config, checker).await?;
        apply(db, http, config, &outcomes).await
    };
    if let Err(e) = result.await {
        tracing::warn!("server alert check failed: {e:#}");
    }
}

/// Web process: alert when the scheduler has stopped writing samples
/// (it cannot report its own death).
pub async fn watch_scheduler(db: sqlx::PgPool, config: Config) {
    let http = super::http_client();
    loop {
        tokio::time::sleep(Duration::from_secs(5 * 60)).await;
        let latest: Result<Option<(DateTime<Utc>,)>, _> =
            sqlx::query_as("SELECT taken_at FROM server_metric ORDER BY taken_at DESC LIMIT 1").fetch_optional(&db).await;
        let Ok(Some((at,))) = latest else { continue };
        let minutes = (Utc::now() - at).num_minutes();
        let found = (minutes > SCHEDULER_SILENT_MINUTES)
            .then(|| Finding {
                title: "스케줄러 멈춤".into(), detail: format!("{minutes}분째 서버 기록 없음, 데이터 수집과 알림도 멈춤")
            });
        if let Err(e) = apply(&db, &http, &config, &[("scheduler".into(), found)]).await {
            tracing::warn!("scheduler watch failed: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hysteresis() {
        assert!(!over(79.0, TEMP, false));
        assert!(over(80.0, TEMP, false));
        assert!(over(77.0, TEMP, true));
        assert!(!over(74.0, TEMP, true));
    }

    #[test]
    fn job_alerts() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let day = Duration::from_secs(86400);
        let check = |job: &str, ok, failures, success: &str, now: &str, uptime| {
            job_outcome(job, ok, failures, "ECOS 500", Some(t(success)), t(now), uptime).map(|(_, f)| f.map(|f| f.title))
        };
        let (due, later) = ("2026-12-07T18:00:00Z", "2026-12-07T20:30:00Z");
        let yesterday = "2026-12-06T18:00:08Z";
        assert_eq!(check("sync_analytics", Some(false), 2, yesterday, later, day), None, "undecided until the third failure");
        assert_eq!(check("sync_analytics", Some(false), 3, yesterday, later, day), Some(Some("수집 작업 실패 sync_analytics".into())));
        assert_eq!(check("sync_analytics", Some(true), 0, "2026-12-07T18:00:08Z", later, day), Some(None));
        // Still running, or never started, long after it was due.
        assert_eq!(check("sync_analytics", None, 0, yesterday, due, day), None);
        assert_eq!(check("sync_analytics", None, 0, yesterday, later, day), Some(Some("수집 작업 지연 sync_analytics".into())));
        assert_eq!(check("sync_analytics", Some(true), 0, yesterday, later, day), Some(Some("수집 작업 지연 sync_analytics".into())));
        // The scheduler came back a minute ago and is about to catch up.
        assert_eq!(check("sync_analytics", Some(true), 0, yesterday, later, Duration::from_secs(60)), None);
        // An hour-long job gets its whole time limit first.
        assert_eq!(check("sync_apt_trades", None, 0, "2026-12-06T18:00:00Z", later, day), None);
        assert_eq!(check("sync_removed", Some(false), 9, yesterday, later, day), Some(None), "a removed job clears its alert");
    }

    #[test]
    fn data_alerts() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let today = d("2027-03-09");
        let latest = [
            ("fx_usd".to_string(), today),
            ("mk_kospi".to_string(), d("2027-02-22")),
            ("mk_kosdaq".to_string(), d("2027-02-23")),
            ("mk_kospi_value".to_string(), d("2027-03-08")),
            ("gk_close".to_string(), d("2027-02-22")),
        ];
        let out: HashMap<String, Option<Finding>> = data_outcomes(&latest, |job| job != "sync_gold_price", today).into_iter().collect();
        assert_eq!(out.len(), 2, "no outcome for a failing job or a group without values");
        assert_eq!(out["data:fx"], None);
        let stocks = out["data:stocks"].as_ref().unwrap();
        assert_eq!(stocks.title, "데이터 갱신 지연 코스피·코스닥");
        assert!(stocks.detail.starts_with("mk_kospi 외 1개, 마지막 값 2027-02-22, 영업일 기준 10일 지남 (허용 4일)"), "{}", stocks.detail);

        // Repeated once a day, not every six hours.
        let now = Utc::now();
        let open = |hours| -> HashMap<String, Open> {
            let at = now - chrono::Duration::hours(hours);
            [("data:stocks".to_string(), Open { title: "t".into(), started: at, sent: Some(at) })].into()
        };
        let late = vec![("data:stocks".to_string(), out["data:stocks"].clone())];
        assert_eq!(plan(&late, &open(7), now).keep, ["data:stocks"]);
        assert_eq!(plan(&late, &open(24), now).send, ["data:stocks"]);
    }

    #[test]
    fn plans_messages() {
        let now = DateTime::parse_from_rfc3339("2026-12-07T12:00:00Z").unwrap().with_timezone(&Utc);
        let f = |t: &str| Some(Finding { title: t.into(), detail: "d".into() });
        let h = |n: i64| now - chrono::Duration::minutes(n);
        let o = |title: &str, started, sent| Open { title: title.into(), started, sent };
        let open: HashMap<String, Open> = [
            ("old", o("오래된 문제", h(420), Some(h(360)))),
            ("recent", o("최근 문제", h(60), Some(h(60)))),
            ("unsent", o("못 보낸 문제", h(60), None)),
            ("fixed", o("고친 문제", h(90), Some(h(90)))),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let outcomes = vec![
            ("new".to_string(), f("새 문제")),
            ("old".to_string(), f("오래된 문제")),
            ("recent".to_string(), f("최근 문제")),
            ("unsent".to_string(), f("못 보낸 문제")),
            ("fixed".to_string(), None),
            ("fine".to_string(), None),
        ];
        let p = plan(&outcomes, &open, now);
        assert_eq!(
            p.lines,
            ["🔴 새 문제: d", "🟠 계속 오래된 문제: d (7시간째)", "🔴 못 보낸 문제: d", "✅ 해결 고친 문제 (1시간 30분 만에)"]
        );
        assert_eq!(p.send, ["new", "old", "unsent"]);
        assert_eq!(p.keep, ["recent"]);
        assert_eq!(p.resolved, ["fixed"]);
    }
}
