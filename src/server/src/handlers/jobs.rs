//! /admin/system/jobs/: every scheduler job at a glance (status, last and
//! next run, usual duration, recent results), problems first, with group
//! and status filters; /admin/system/jobs/<job>/ shows one job's run
//! history. The list comes from `scheduler::JOBS`, so a newly registered
//! job appears here without template changes; jobs found only in the
//! database (removed from the schedule, or manual-only) are listed too.
//! Reads `scheduler_job_status` and `scheduler_job_run`; the "지금 실행"
//! button writes a row to `scheduler_job_request`, which the scheduler
//! picks up within 10 seconds (the web process never runs a job itself).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::{Value as Json, json};

use crate::app::{AppError, HandlerResult, Req, Shared, redirect, render};
use crate::jobs::scheduler::{self, Trigger};
use crate::sysinfo::duration_ko;

/// Results shown per job in the list (oldest to newest, left to right).
const STRIP_RUNS: i64 = 14;
/// Runs on a job's own page.
const DETAIL_RUNS: i64 = 100;
const OTHER_GROUP: &str = "기타";

type StatusRow = (String, DateTime<Utc>, Option<DateTime<Utc>>, Option<DateTime<Utc>>, Option<bool>, Option<i64>, i32, String);
type RunRow = (String, String, DateTime<Utc>, Option<DateTime<Utc>>, Option<bool>, Option<i64>, String);
/// Latest "지금 실행" request: requested, picked, outcome.
type RequestRow = (DateTime<Utc>, Option<DateTime<Utc>>, Option<String>);

/// A request the scheduler has not picked up after this long means the
/// scheduler is not polling (down or stuck).
const REQUEST_LATE_SECS: i64 = 120;
/// How long a handled request's outcome stays on the job page.
const REQUEST_SHOW_MINUTES: i64 = 30;

fn kst(dt: &DateTime<Utc>) -> String {
    dt.with_timezone(&chrono_tz::Asia::Seoul).format("%m-%d %H:%M").to_string()
}

fn ago(dt: &DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (now - *dt).num_seconds();
    if secs < 60 { "방금".to_string() } else { format!("{} 전", duration_ko(secs as u64)) }
}

fn until(dt: &DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (*dt - now).num_seconds();
    if secs < 60 { "곧".to_string() } else { format!("{} 후", duration_ko(secs as u64)) }
}

/// "820ms", "3.2초", "1시간 3분".
pub fn fmt_ms(ms: i64) -> String {
    match ms {
        ms if ms < 1000 => format!("{}ms", ms.max(0)),
        ms if ms < 60_000 => format!("{:.1}초", ms as f64 / 1000.0),
        ms => duration_ko((ms / 1000) as u64),
    }
}

/// Run times in KST, e.g. "매일 03·10·16시" or "하루 14회 (07~20시)".
pub fn schedule_text(utc_hours: &[u32]) -> String {
    let mut hours: Vec<u32> = utc_hours.iter().map(|h| (h + 9) % 24).collect();
    hours.sort_unstable();
    match hours.as_slice() {
        [] => "수동 실행".to_string(),
        [first, .., last] if hours.len() >= 6 => format!("하루 {}회 ({first:02}~{last:02}시)", hours.len()),
        _ => format!("매일 {}시", hours.iter().map(|h| format!("{h:02}")).collect::<Vec<_>>().join("·")),
    }
}

/// Middle value of the successful runs' durations.
pub fn typical_ms(runs: &[&RunRow]) -> Option<i64> {
    let mut ms: Vec<i64> = runs.iter().filter(|r| r.4 == Some(true)).filter_map(|r| r.5).collect();
    if ms.is_empty() {
        return None;
    }
    ms.sort_unstable();
    Some(ms[ms.len() / 2])
}

/// A run in progress for longer than this has most likely been cut off
/// (scheduler restarted) rather than still working.
fn stalled_after_secs(typical: Option<i64>) -> i64 {
    (typical.unwrap_or(0) / 1000 * 3).max(2 * 3600)
}

/// Sort key: failing, late or stuck, running, never run, fine.
pub fn rank(level: &str) -> u8 {
    match level {
        "error" => 0,
        "warn" => 1,
        "running" => 2,
        "unknown" => 3,
        _ => 4,
    }
}

/// `current`: the job's newest run while its status says it is running.
fn run_json(run: &RunRow, current: bool, now: DateTime<Utc>) -> Json {
    let (_, trigger, started, finished, ok, ms, message) = run;
    let (level, result) = match ok {
        Some(true) => ("ok", "성공"),
        Some(false) => ("error", "실패"),
        None if current && finished.is_none() => ("running", "실행 중"),
        None => ("stopped", "중단됨"),
    };
    let duration = match ok {
        Some(_) => ms.map(fmt_ms),
        None if level == "running" => Some(format!("{}째", duration_ko((now - *started).num_seconds().max(0) as u64))),
        None => None,
    };
    json!({
        "level": level,
        "result": result,
        "started": kst(started),
        "ago": ago(started, now),
        "trigger": Trigger::label(trigger),
        "duration": duration,
        "message": match ok {
            Some(true) => "",
            None if level == "stopped" && finished.is_some() && !message.is_empty() => message.as_str(),
            None if level == "stopped" => "끝난 기록 없음 (실행 중에 scheduler가 다시 시작된 것으로 보임)",
            _ => message.as_str(),
        },
        "title": format!("{} {} · {}{}", kst(started), Trigger::label(trigger), result, duration.as_deref().map(|d| format!(" · {d}")).unwrap_or_default()),
    })
}

/// One job's summary for the list, the system page and the job page.
fn job_json(name: &str, status: Option<&StatusRow>, runs: &[&RunRow], now: DateTime<Utc>) -> Json {
    let info = scheduler::info(name);
    let label = info.map(|i| i.label).unwrap_or(name);
    let group = info.map(|i| i.group).unwrap_or(OTHER_GROUP);
    let hours = scheduler::hours_of(name);
    let next = scheduler::next_run_of(name, now);
    let typical = typical_ms(runs);
    let finished: Vec<&&RunRow> = runs.iter().filter(|r| r.4.is_some() && (now - r.2).num_days() < 7).collect();
    let rate = (!finished.is_empty()).then(|| format!("{}/{}", finished.iter().filter(|r| r.4 == Some(true)).count(), finished.len()));
    let base = json!({
        "name": name,
        "label": label,
        "group": group,
        "registered": info.is_some(),
        "schedule": schedule_text(&hours),
        "next": next.map(|t| json!({"at": kst(&t), "in": until(&t, now)})),
        "typical": typical.map(fmt_ms),
        "rate": rate,
        "command": format!("docker compose run --rm scheduler {}", name.replace('_', "-")),
        "url": format!("/admin/system/jobs/{name}/"),
    });
    let Some((_, started, finished_at, success, ok, ms, failures, message)) = status else {
        let mut out = base;
        out["level"] = json!("unknown");
        out["status"] = json!("기록 없음");
        out["note"] = json!(if hours.is_empty() {
            "실행 기록이 없습니다."
        } else {
            "아직 실행되지 않았습니다. 다음 정기 실행을 기다리는 중입니다."
        });
        out["runs"] = json!([]);
        return out;
    };
    let elapsed = (now - *started).num_seconds().max(0);
    // Closed by the scheduler at startup: the run was cut off by a restart.
    let interrupted = ok.is_none() && finished_at.is_some_and(|f| f >= *started);
    let stale = success.is_none_or(|s| (now - s).num_hours() > scheduler::longest_gap_hours(name) as i64 + 2) && !hours.is_empty();
    let (level, status_text, note) = match ok {
        None if interrupted => (
            "warn",
            "중단됨".to_string(),
            "scheduler가 다시 시작되어 실행이 끊겼습니다. 놓친 정기 실행은 다시 켜진 뒤 2분 안에 보충합니다.".to_string(),
        ),
        None if elapsed > stalled_after_secs(typical) => {
            ("warn", "중단됨".to_string(), "끝난 기록이 없습니다. 실행 중에 scheduler가 다시 시작되었을 수 있습니다.".to_string())
        }
        None => (
            "running",
            format!("실행 중 · {}째", duration_ko(elapsed as u64)),
            typical.map(|t| format!("보통 {} 걸립니다.", fmt_ms(t))).unwrap_or_default(),
        ),
        Some(false) => ("error", format!("실패 {failures}회 연속"), String::new()),
        Some(true) if stale => ("warn", "성공 기록이 오래됨".to_string(), "정기 실행을 놓쳤을 수 있습니다.".to_string()),
        Some(true) => ("ok", "정상".to_string(), String::new()),
    };
    // A failed run is tried again an hour after it ended.
    let retry = (*ok == Some(false)).then(|| finished_at.map(|f| f + scheduler::RETRY_DELAY)).flatten().filter(|t| *t > now);
    let mut strip: Vec<Json> =
        runs.iter().take(STRIP_RUNS as usize).enumerate().map(|(i, r)| run_json(r, i == 0 && level == "running", now)).collect();
    strip.reverse();
    let mut out = base;
    out["level"] = json!(level);
    out["status"] = json!(status_text);
    out["note"] = json!(note);
    out["message"] = json!(if *ok == Some(false) { message.as_str() } else { "" });
    out["started"] = json!({"at": kst(started), "ago": ago(started, now)});
    out["trigger"] = json!(runs.first().filter(|r| r.2 == *started).map(|r| Trigger::label(&r.1)));
    out["duration"] = json!(ms.filter(|_| finished_at.is_some() && ok.is_some()).map(fmt_ms));
    out["success"] = json!(success.as_ref().map(|s| json!({"at": kst(s), "ago": ago(s, now)})));
    out["retry"] = json!(retry.map(|t| json!({"at": kst(&t), "in": until(&t, now)})));
    out["runs"] = json!(strip);
    out
}

async fn status_rows(app: &Shared) -> anyhow::Result<Vec<StatusRow>> {
    Ok(sqlx::query_as(
        "SELECT job, last_started_at, last_finished_at, last_success_at, ok, duration_ms, failures, message FROM scheduler_job_status",
    )
    .fetch_all(&app.db)
    .await?)
}

/// Every job, in `JOBS` order then unregistered ones by name. The run
/// history is optional: before the migration runs the list still works.
pub async fn load(app: &Shared) -> anyhow::Result<Vec<Json>> {
    let status = status_rows(app).await?;
    let runs: Vec<RunRow> = sqlx::query_as(
        "SELECT job, trigger, started_at, finished_at, ok, duration_ms, message FROM (
           SELECT *, row_number() OVER (PARTITION BY job ORDER BY started_at DESC, id DESC) AS n
           FROM scheduler_job_run WHERE started_at > now() - interval '30 days') r
         WHERE n <= 20 ORDER BY job, started_at DESC, id DESC",
    )
    .fetch_all(&app.db)
    .await
    .unwrap_or_default();
    let now = Utc::now();
    let by_name: HashMap<&str, &StatusRow> = status.iter().map(|r| (r.0.as_str(), r)).collect();
    let mut names: Vec<&str> = scheduler::JOBS.iter().map(|j| j.name).collect();
    let mut extra: Vec<&str> = status.iter().map(|r| r.0.as_str()).filter(|n| scheduler::info(n).is_none()).collect();
    extra.sort_unstable();
    names.extend(extra);
    Ok(names
        .into_iter()
        .map(|name| {
            let job_runs: Vec<&RunRow> = runs.iter().filter(|r| r.0 == name).collect();
            job_json(name, by_name.get(name).copied(), &job_runs, now)
        })
        .collect())
}

fn count(jobs: &[Json], f: impl Fn(&Json) -> bool) -> usize {
    jobs.iter().filter(|j| f(j)).count()
}

pub fn is_problem(job: &Json) -> bool {
    job["level"] == "error" || job["level"] == "warn"
}

/// Counts for the summary tiles and filter links.
pub fn counts(jobs: &[Json]) -> Json {
    json!({
        "all": jobs.len(),
        "error": count(jobs, |j| j["level"] == "error"),
        "warn": count(jobs, |j| j["level"] == "warn"),
        "problem": count(jobs, is_problem),
        "running": count(jobs, |j| j["level"] == "running"),
        "ok": count(jobs, |j| j["level"] == "ok"),
        "unknown": count(jobs, |j| j["level"] == "unknown"),
    })
}

/// Jobs sorted for the "needs attention" block: problems, worst first.
pub fn problems(jobs: &[Json]) -> Vec<Json> {
    let mut out: Vec<Json> = jobs.iter().filter(|j| is_problem(j)).cloned().collect();
    out.sort_by_key(|j| rank(j["level"].as_str().unwrap_or("")));
    out
}

/// The soonest scheduled run: (when, "in", job labels).
fn next_round(now: DateTime<Utc>) -> Option<Json> {
    let (at, jobs) = scheduler::upcoming(now).into_iter().next()?;
    let labels: Vec<&str> = jobs.iter().map(|j| scheduler::info(j).map(|i| i.label).unwrap_or(j)).collect();
    Some(json!({"at": kst(&at), "in": until(&at, now), "jobs": labels}))
}

pub async fn list(app: &Shared, req: Req) -> HandlerResult {
    let jobs = load(app).await?;
    let now = Utc::now();
    let show = req.get("show").filter(|s| matches!(*s, "problem" | "running")).map(|s| s.to_string());
    let group = req.get("group").filter(|g| jobs.iter().any(|j| j["group"] == *g)).map(|g| g.to_string());
    let shown: Vec<&Json> = jobs
        .iter()
        .filter(|j| match show.as_deref() {
            Some("problem") => is_problem(j),
            Some("running") => j["level"] == "running",
            _ => true,
        })
        .filter(|j| group.as_deref().is_none_or(|g| j["group"] == g))
        .collect();
    // Sections in GROUPS order, then "기타".
    let mut order: Vec<&str> = scheduler::GROUPS.to_vec();
    order.push(OTHER_GROUP);
    let groups: Vec<Json> = order
        .iter()
        .filter_map(|g| {
            let items: Vec<&&Json> = shown.iter().filter(|j| j["group"] == *g).collect();
            (!items.is_empty()).then(|| json!({"name": g, "jobs": items}))
        })
        .collect();
    let group_links: Vec<Json> = order
        .iter()
        .filter_map(|g| {
            let in_group: Vec<&Json> = jobs.iter().filter(|j| j["group"] == *g).collect();
            (!in_group.is_empty())
                .then(|| json!({"name": g, "count": in_group.len(), "problem": in_group.iter().filter(|j| is_problem(j)).count()}))
        })
        .collect();
    let upcoming: Vec<Json> = scheduler::upcoming(now)
        .into_iter()
        .map(|(at, names)| {
            let labels: Vec<Json> = names
                .iter()
                .map(|n| json!({"name": n, "label": scheduler::info(n).map(|i| i.label).unwrap_or(n), "url": format!("/admin/system/jobs/{n}/")}))
                .collect();
            json!({"at": kst(&at), "hour": at.with_timezone(&chrono_tz::Asia::Seoul).format("%H:%M").to_string(),
                   "in": until(&at, now), "jobs": labels})
        })
        .collect();
    render(
        app,
        &req,
        "admin/jobs.html",
        json!({
            "counts": counts(&jobs),
            "problems": problems(&jobs),
            "groups": groups,
            "group_links": group_links,
            "show": show,
            "group": group,
            "shown": shown.len(),
            "next_round": next_round(now),
            "upcoming": upcoming,
            "now": now.with_timezone(&chrono_tz::Asia::Seoul).format("%m-%d %H:%M").to_string(),
            "retry_minutes": scheduler::RETRY_DELAY.as_secs() / 60,
        }),
    )
    .await
}

pub async fn detail(app: &Shared, req: Req) -> HandlerResult {
    let name = req.route.param("job").to_string();
    let status: Option<StatusRow> = sqlx::query_as(
        "SELECT job, last_started_at, last_finished_at, last_success_at, ok, duration_ms, failures, message
         FROM scheduler_job_status WHERE job = $1",
    )
    .bind(&name)
    .fetch_optional(&app.db)
    .await?;
    if status.is_none() && scheduler::info(&name).is_none() {
        return Err(AppError::NotFound);
    }
    let runs: Vec<RunRow> = sqlx::query_as(
        "SELECT job, trigger, started_at, finished_at, ok, duration_ms, message FROM scheduler_job_run
         WHERE job = $1 ORDER BY started_at DESC, id DESC LIMIT $2",
    )
    .bind(&name)
    .bind(DETAIL_RUNS)
    .fetch_all(&app.db)
    .await
    .unwrap_or_default();
    let now = Utc::now();
    let refs: Vec<&RunRow> = runs.iter().collect();
    let job = job_json(&name, status.as_ref(), &refs[..refs.len().min(20)], now);
    let running = job["level"] == "running";
    let request: Option<RequestRow> =
        sqlx::query_as("SELECT requested_at, picked_at, outcome FROM scheduler_job_request WHERE job = $1 ORDER BY id DESC LIMIT 1")
            .bind(&name)
            .fetch_optional(&app.db)
            .await
            .ok()
            .flatten();
    let request = request_json(request.as_ref(), now);
    let can_request = job["registered"] == true && !running && request["pending"] != true;
    let month: Vec<&RunRow> = runs.iter().filter(|r| r.4.is_some() && (now - r.2).num_days() < 30).collect();
    let longest = runs.iter().filter(|r| r.4 == Some(true)).filter_map(|r| r.5).max();
    let kst_hours: Vec<String> = {
        let mut h: Vec<u32> = scheduler::hours_of(&name).iter().map(|h| (h + 9) % 24).collect();
        h.sort_unstable();
        h.iter().map(|h| format!("{h:02}:00")).collect()
    };
    render(
        app,
        &req,
        "admin/job.html",
        json!({
            "job": job,
            "runs": runs.iter().enumerate().map(|(i, r)| run_json(r, running && i == 0, now)).collect::<Vec<_>>(),
            "hours": kst_hours,
            "longest": longest.map(fmt_ms),
            "month_rate": (!month.is_empty()).then(|| format!("{}/{}", month.iter().filter(|r| r.4 == Some(true)).count(), month.len())),
            "keep_days": crate::jobs::monitor::RUN_KEEP_DAYS,
            "limit": DETAIL_RUNS,
            "retry_minutes": scheduler::RETRY_DELAY.as_secs() / 60,
            "request": request,
            "can_request": can_request,
            // Reload while something is about to change, so the page can be left open.
            "auto_refresh": running || request["pending"] == true,
        }),
    )
    .await
}

/// The latest "지금 실행" request as shown on the job page: waiting, late
/// (the scheduler is not picking it up), or what happened to it, for
/// `REQUEST_SHOW_MINUTES` after it was handled. Null when there is nothing
/// worth showing.
pub fn request_json(row: Option<&RequestRow>, now: DateTime<Utc>) -> Json {
    let Some((requested, picked, outcome)) = row else { return Json::Null };
    let at = kst(requested);
    let Some(picked) = picked else {
        let waited = (now - *requested).num_seconds();
        return if waited > REQUEST_LATE_SECS {
            json!({"pending": true, "level": "error",
                   "text": format!("{at}에 요청했지만 {} 동안 시작되지 않았습니다. scheduler가 멈췄을 수 있으니 서버 상태를 확인하세요.", duration_ko(waited as u64))})
        } else {
            json!({"pending": true, "level": "running", "text": format!("{at}에 실행을 요청했습니다. scheduler가 10초 안에 시작합니다.")})
        };
    };
    if (now - *picked).num_minutes() >= REQUEST_SHOW_MINUTES {
        return Json::Null;
    }
    let (level, text) = match outcome.as_deref() {
        Some("started") => ("ok", format!("{at} 요청으로 실행을 시작했습니다.")),
        Some("woke") => ("ok", format!("{at} 요청으로 재시도 대기 중이던 작업을 바로 실행했습니다.")),
        Some("busy") => ("warn", format!("{at} 요청은 이미 실행 중이라 건너뛰었습니다.")),
        Some("expired") => ("warn", format!("{at} 요청은 1시간 넘게 처리되지 않아 취소했습니다.")),
        Some("unknown") => ("error", format!("{at} 요청: scheduler에 등록되지 않은 작업이라 실행하지 않았습니다.")),
        _ => ("running", format!("{at} 요청을 scheduler가 받았습니다.")),
    };
    json!({"pending": false, "level": level, "text": text})
}

/// POST /admin/system/jobs/<job>/run/: ask the scheduler to run a
/// registered job now. One pending request per job; a second tap while one
/// waits does nothing.
pub async fn request_run(app: &Shared, mut req: Req, user: &crate::auth::User) -> HandlerResult {
    let name = req.route.param("job").to_string();
    let Some(info) = scheduler::info(&name) else { return Err(AppError::NotFound) };
    let back = format!("/admin/system/jobs/{}/", info.name);
    if !req.is_post() {
        return Ok(redirect(&back, false));
    }
    req.form().await?;
    sqlx::query("DELETE FROM scheduler_job_request WHERE requested_at < now() - make_interval(days => $1)")
        .bind(crate::jobs::monitor::RUN_KEEP_DAYS)
        .execute(&app.db)
        .await?;
    sqlx::query(
        "INSERT INTO scheduler_job_request (job, requested_by) VALUES ($1, $2)
         ON CONFLICT (job) WHERE picked_at IS NULL DO NOTHING",
    )
    .bind(info.name)
    .bind(&user.username)
    .execute(&app.db)
    .await?;
    Ok(redirect(&format!("{back}?requested=1"), false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn run(started: &str, ok: Option<bool>, ms: Option<i64>) -> RunRow {
        ("sync_apt_trades".into(), "schedule".into(), t(started), ok.map(|_| t(started)), ok, ms, String::new())
    }

    #[test]
    fn formats() {
        assert_eq!(fmt_ms(820), "820ms");
        assert_eq!(fmt_ms(3_210), "3.2초");
        assert_eq!(fmt_ms(3_780_000), "1시간 3분");
        assert_eq!(schedule_text(&[18]), "매일 03시");
        assert_eq!(schedule_text(&[1, 7, 18]), "매일 03·10·16시");
        assert_eq!(schedule_text(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 22, 23]), "하루 14회 (07~20시)");
        assert_eq!(schedule_text(&[]), "수동 실행");
        let mut levels = ["ok", "running", "error", "unknown", "warn"];
        levels.sort_by_key(|l| rank(l));
        assert_eq!(levels, ["error", "warn", "running", "unknown", "ok"]);
    }

    #[test]
    fn running_long_job_is_not_stalled_early() {
        // sync_apt_trades usually takes about an hour.
        let runs = [
            run("2026-12-10T17:00:00Z", None, None),
            run("2026-12-09T17:00:00Z", Some(true), Some(3_600_000)),
            run("2026-12-08T17:00:00Z", Some(true), Some(3_900_000)),
            run("2026-12-07T17:00:00Z", Some(false), Some(5_000)),
        ];
        let refs: Vec<&RunRow> = runs.iter().collect();
        assert_eq!(typical_ms(&refs), Some(3_900_000));
        let status: StatusRow =
            ("sync_apt_trades".into(), t("2026-12-10T17:00:00Z"), None, Some(t("2026-12-09T18:00:00Z")), None, None, 0, String::new());
        let at = |now: &str| job_json("sync_apt_trades", Some(&status), &refs, t(now));
        let job = at("2026-12-10T19:30:00Z");
        assert_eq!(job["level"], "running");
        assert_eq!(job["status"], "실행 중 · 2시간 30분째");
        assert_eq!(job["runs"].as_array().unwrap().last().unwrap()["level"], "running");
        assert_eq!(job["runs"][0]["level"], "error");
        assert_eq!(job["rate"], "2/3");
        assert_eq!(job["group"], "부동산");
        assert_eq!(at("2026-12-10T20:20:00Z")["level"], "warn");
    }

    #[test]
    fn failed_job_shows_retry_and_unknown_job_has_no_schedule() {
        let status: StatusRow = (
            "sync_disclosures".into(),
            t("2026-12-10T05:00:00Z"),
            Some(t("2026-12-10T05:00:02Z")),
            Some(t("2026-12-10T04:00:01Z")),
            Some(false),
            Some(2000),
            1,
            "OpenDART 500".into(),
        );
        let job = job_json("sync_disclosures", Some(&status), &[], t("2026-12-10T05:10:00Z"));
        assert_eq!(job["level"], "error");
        assert_eq!(job["retry"]["at"], "12-10 15:00");
        assert_eq!(job["next"]["at"], "12-10 15:00");
        assert_eq!(job["message"], "OpenDART 500");
        let other = job_json("sync_old_thing", None, &[], t("2026-12-10T05:10:00Z"));
        assert_eq!((other["group"].as_str(), other["schedule"].as_str(), other["next"].is_null()), (Some("기타"), Some("수동 실행"), true));
    }

    #[test]
    fn interrupted_run_is_shown_as_stopped_at_once() {
        let runs = [
            (
                "sync_apt_trades".to_string(),
                "schedule".to_string(),
                t("2026-12-18T17:00:00Z"),
                Some(t("2026-12-18T17:20:00Z")),
                None,
                None,
                scheduler::INTERRUPTED.to_string(),
            ),
            run("2026-12-17T17:00:00Z", Some(true), Some(900_000)),
        ];
        let refs: Vec<&RunRow> = runs.iter().collect();
        let status: StatusRow = (
            "sync_apt_trades".into(),
            t("2026-12-18T17:00:00Z"),
            Some(t("2026-12-18T17:20:00Z")),
            Some(t("2026-12-17T17:15:00Z")),
            None,
            None,
            0,
            scheduler::INTERRUPTED.into(),
        );
        // Five minutes after the restart: well within the stall timeout.
        let job = job_json("sync_apt_trades", Some(&status), &refs, t("2026-12-18T17:25:00Z"));
        assert_eq!(job["level"], "warn");
        assert_eq!(job["status"], "중단됨");
        let newest = job["runs"].as_array().unwrap().last().unwrap().clone();
        assert_eq!((newest["level"].as_str(), newest["message"].as_str()), (Some("stopped"), Some(scheduler::INTERRUPTED)));
        // A new run after that counts as running again.
        let restarted: StatusRow = ("sync_apt_trades".into(), t("2026-12-18T17:22:00Z"), status.2, status.3, None, None, 0, String::new());
        assert_eq!(job_json("sync_apt_trades", Some(&restarted), &[], t("2026-12-18T17:25:00Z"))["level"], "running");
    }

    #[test]
    fn run_request_states() {
        let now = t("2026-12-18T12:10:00Z");
        assert!(request_json(None, now).is_null());
        let pending = request_json(Some(&(t("2026-12-18T12:09:30Z"), None, None)), now);
        assert_eq!((pending["pending"].as_bool(), pending["level"].as_str()), (Some(true), Some("running")));
        assert!(pending["text"].as_str().unwrap().contains("12-18 21:09에 실행을 요청했습니다"));
        let late = request_json(Some(&(t("2026-12-18T12:05:00Z"), None, None)), now);
        assert_eq!(late["level"], "error");
        assert!(late["text"].as_str().unwrap().contains("5분 동안 시작되지 않았습니다"), "{late}");
        let busy = request_json(Some(&(t("2026-12-18T12:00:00Z"), Some(t("2026-12-18T12:00:05Z")), Some("busy".into()))), now);
        assert_eq!((busy["pending"].as_bool(), busy["level"].as_str()), (Some(false), Some("warn")));
        let woke = request_json(Some(&(t("2026-12-18T12:00:00Z"), Some(t("2026-12-18T12:00:05Z")), Some("woke".into()))), now);
        assert!(woke["text"].as_str().unwrap().contains("재시도 대기 중이던"));
        let old = request_json(Some(&(t("2026-12-18T11:00:00Z"), Some(t("2026-12-18T11:00:05Z")), Some("started".into()))), now);
        assert!(old.is_null(), "handled requests disappear after a while");
    }
}
