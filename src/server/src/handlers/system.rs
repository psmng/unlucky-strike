//! /admin/system/: the production Raspberry Pi at a glance. Host numbers
//! come from the kernel (/proc, /sys) at request time, history from the
//! scheduler's 5-minute samples (`server_metric`), job outcomes from
//! `scheduler_job_status`, plus PostgreSQL stats, reachability of the other
//! containers, the HTTPS certificate nginx serves and the deploy-time DB
//! dumps. Admin only; nothing here is shown on public pages.
//!
//! /admin/system/live/ returns the live numbers as JSON for the page's
//! 5-second refresh.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::{Value as Json, json};

use crate::app::{HandlerResult, Req, Shared, json as json_response, render};
use crate::jobs::scheduler;
use crate::sysinfo::{self, bytes, duration_ko};

/// Set by the deploy workflow when it builds the binary.
pub const BUILD_SHA: Option<&str> = option_env!("BUILD_SHA");
pub const BUILD_PR: Option<&str> = option_env!("BUILD_PR");
const REPO_URL: &str = "https://github.com/psmng/unlucky-strike";

/// (hours, label, bucket seconds) for the history charts.
const PERIODS: &[(i32, &str, i64)] = &[(6, "6시간", 300), (24, "24시간", 300), (168, "7일", 1800), (336, "14일", 3600)];
const DEFAULT_HOURS: i32 = 24;

/// Other containers in docker-compose.yml, reached by service name.
const NGINX: &str = "nginx:80";
const NGINX_TLS: &str = "nginx:443";
const GRAFANA: &str = "grafana:3000";

const JOB_LABELS: &[(&str, &str)] = &[
    ("sync_disclosures", "공시 (OpenDART)"),
    ("sync_finance_calendar", "공모주 청약 일정 (OpenDART)"),
    ("sync_exchange_rates", "환율 (ECOS)"),
    ("sync_interest_rates", "금리 (ECOS)"),
    ("sync_market_data", "코스피·코스닥·유가 (ECOS, FRED)"),
    ("sync_macro_data", "거시지표·알림 (ECOS, FRED)"),
    ("sync_financial_products", "예금·적금·대출 상품 (금감원)"),
    ("sync_history_data", "장기 시계열 (ECOS, FRED)"),
    ("sync_analytics", "방문 분석 (GA4, Search Console)"),
    ("sync_indexnow", "IndexNow 제출"),
];

/// "ok", "warn" or "error" for a value against two thresholds.
pub fn level(value: f64, warn: f64, error: f64) -> &'static str {
    if value >= error {
        "error"
    } else if value >= warn {
        "warn"
    } else {
        "ok"
    }
}

fn worst<'a>(levels: impl IntoIterator<Item = &'a str>) -> &'a str {
    let rank = |l: &str| match l {
        "error" => 3,
        "warn" => 2,
        "unknown" => 1,
        _ => 0,
    };
    levels.into_iter().max_by_key(|l| rank(l)).unwrap_or("ok")
}

fn ago(dt: &DateTime<Utc>) -> String {
    let secs = (Utc::now() - *dt).num_seconds();
    if secs < 60 { "방금".to_string() } else { format!("{} 전", duration_ko(secs as u64)) }
}

fn kst(dt: &DateTime<Utc>) -> String {
    dt.with_timezone(&chrono_tz::Asia::Seoul).format("%m-%d %H:%M").to_string()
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

fn site_host(site_url: &str) -> String {
    let rest = site_url.split_once("://").map(|(_, r)| r).unwrap_or(site_url);
    rest.split(['/', ':']).next().unwrap_or("").to_string()
}

/// Connect time to another container, or why it failed.
async fn reach(addr: &str) -> Result<u128, String> {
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

async fn tls_check(site_url: &str) -> Result<(i32, String), String> {
    let host = site_host(site_url);
    let task = tokio::task::spawn_blocking(move || tls_expiry(NGINX_TLS, &host));
    match tokio::time::timeout(Duration::from_secs(5), task).await {
        Ok(Ok(result)) => result,
        _ => Err("5초 안에 응답 없음".into()),
    }
}

struct Backup {
    name: String,
    size: u64,
    modified: DateTime<Utc>,
}

/// `db-*.sql.gz` dumps in `dir`, newest first; None when the folder is not mounted.
fn backups(dir: &Path) -> Option<Vec<Backup>> {
    let mut out: Vec<Backup> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("db-") && name.ends_with(".sql.gz")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            Some(Backup { name, size: meta.len(), modified: meta.modified().ok()?.into() })
        })
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.modified));
    Some(out)
}

/// One line per data series of a history chart, in a 720x140 box. Gaps of
/// more than two buckets (scheduler down) break the line.
pub fn line_chart(points: &[(i64, Option<f64>)], start: i64, end: i64, lo: f64, hi: f64, bucket: i64) -> Vec<String> {
    const W: f64 = 720.0;
    const H: f64 = 140.0;
    let span = (end - start).max(1) as f64;
    let mut segments: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut last_ts: Option<i64> = None;
    for (ts, value) in points {
        let Some(v) = value else {
            last_ts = None;
            continue;
        };
        let x = ((ts - start) as f64 / span * W).clamp(0.0, W);
        let y = H - ((v - lo) / (hi - lo).max(f64::EPSILON)).clamp(0.0, 1.0) * H;
        match (last_ts, segments.last_mut()) {
            (Some(prev), Some(seg)) if ts - prev <= bucket * 2 => seg.push((x, y)),
            _ => segments.push(vec![(x, y)]),
        }
        last_ts = Some(*ts);
    }
    segments
        .into_iter()
        .map(|mut seg| {
            if seg.len() == 1 {
                seg.push((seg[0].0 + 1.5, seg[0].1));
            }
            seg.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

fn chart(label: &str, unit: &str, points: &[(i64, Option<f64>)], range: (i64, i64, i64), lo: f64, hi: f64, limit: Option<f64>) -> Json {
    let (start, end, bucket) = range;
    let values: Vec<f64> = points.iter().filter_map(|p| p.1).collect();
    let avg = (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64);
    let max = values.iter().copied().fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
    let fmt = |v: Option<f64>| v.map(|v| format!("{v:.1}{unit}")).unwrap_or_else(|| "-".into());
    json!({
        "label": label,
        "lines": line_chart(points, start, end, lo, hi, bucket),
        "hi": format!("{hi:.0}{unit}"),
        "lo": format!("{lo:.0}{unit}"),
        "limit_y": limit.filter(|l| *l > lo && *l < hi).map(|l| format!("{:.1}", 140.0 - (l - lo) / (hi - lo) * 140.0)),
        "limit": limit.map(|l| format!("{l:.0}{unit}")),
        "avg": fmt(avg),
        "max": fmt(max),
        "empty": values.is_empty(),
    })
}

type MetricRow = (DateTime<Utc>, Option<f64>, Option<f64>, Option<f64>, Option<f64>);

async fn history(app: &Shared, hours: i32, bucket: i64, cores: usize) -> anyhow::Result<Json> {
    let rows: Vec<MetricRow> = sqlx::query_as(
        "SELECT to_timestamp(floor(extract(epoch FROM taken_at) / $2) * $2) AS b,
                avg(cpu_percent)::float8, avg(temp_c)::float8,
                avg(mem_used::float8 / nullif(mem_total, 0) * 100)::float8, avg(load1)::float8
         FROM server_metric WHERE taken_at > now() - make_interval(hours => $1)
         GROUP BY b ORDER BY b",
    )
    .bind(hours)
    .bind(bucket as f64)
    .fetch_all(&app.db)
    .await?;
    let end = Utc::now().timestamp();
    let start = end - hours as i64 * 3600;
    let range = (start, end, bucket);
    let series = |f: fn(&MetricRow) -> Option<f64>| rows.iter().map(|r| (r.0.timestamp(), f(r))).collect::<Vec<_>>();
    let temps = series(|r| r.2);
    let temp_hi = temps.iter().filter_map(|p| p.1).fold(85.0_f64, |m, v| m.max(v + 5.0));
    let loads = series(|r| r.4);
    let load_hi = loads.iter().filter_map(|p| p.1).fold(cores as f64 * 1.25, |m, v| m.max(v * 1.1)).ceil();
    let at = |ts: i64| DateTime::from_timestamp(ts, 0).map(|d| kst(&d)).unwrap_or_default();
    Ok(json!({
        "charts": [
            chart("CPU 사용률", "%", &series(|r| r.1), range, 0.0, 100.0, None),
            chart("SoC 온도", "°C", &temps, range, 30.0, temp_hi, Some(80.0)),
            chart("메모리 사용률", "%", &series(|r| r.3), range, 0.0, 100.0, Some(90.0)),
            chart("부하 (1분 평균)", "", &loads, range, 0.0, load_hi, Some(cores as f64)),
        ],
        "start": at(start),
        "mid": at((start + end) / 2),
        "end": at(end),
        "samples": rows.len(),
    }))
}

type JobRow = (String, DateTime<Utc>, Option<DateTime<Utc>>, Option<DateTime<Utc>>, Option<bool>, Option<i64>, i32, String);

async fn jobs(app: &Shared) -> anyhow::Result<Vec<Json>> {
    let rows: Vec<JobRow> = sqlx::query_as(
        "SELECT job, last_started_at, last_finished_at, last_success_at, ok, duration_ms, failures, message FROM scheduler_job_status",
    )
    .fetch_all(&app.db)
    .await?;
    let by_name: HashMap<&str, &JobRow> = rows.iter().map(|r| (r.0.as_str(), r)).collect();
    let now = Utc::now();
    Ok(scheduler::all_jobs()
        .into_iter()
        .map(|job| {
            let label = JOB_LABELS.iter().find(|(n, _)| *n == job).map(|(_, l)| *l).unwrap_or(job);
            let schedule = schedule_text(&scheduler::hours_of(job));
            let Some((_, started, finished, success, ok, ms, failures, message)) = by_name.get(job).copied() else {
                return json!({"name": job, "label": label, "schedule": schedule, "level": "unknown",
                              "status": "기록 없음", "note": "이 배포 이후 아직 실행되지 않았습니다."});
            };
            let stale = success.is_none_or(|s| (now - s).num_hours() > scheduler::longest_gap_hours(job) as i64 + 2);
            let (level, status) = match ok {
                None if (now - *started).num_hours() >= 2 => ("warn", "중단됨 (끝난 기록 없음)".to_string()),
                None => ("ok", "실행 중".to_string()),
                Some(false) => ("error", format!("실패 {}회 연속", failures)),
                Some(true) if stale => ("warn", "성공 기록이 오래됨".to_string()),
                Some(true) => ("ok", "정상".to_string()),
            };
            json!({
                "name": job,
                "label": label,
                "schedule": schedule,
                "level": level,
                "status": status,
                "message": if *ok == Some(true) { String::new() } else { message.clone() },
                "started": format!("{} ({})", kst(started), ago(started)),
                "duration": ms.filter(|_| finished.is_some()).map(|ms| if ms < 1000 { format!("{ms}ms") } else { format!("{:.1}초", ms as f64 / 1000.0) }),
                "success": success.as_ref().map(|s| format!("{} ({})", kst(s), ago(s))),
            })
        })
        .collect())
}

type DbStats = (String, i64, DateTime<Utc>, i64, i32, i64, i64);

async fn database(app: &Shared) -> anyhow::Result<Json> {
    let start = Instant::now();
    sqlx::query("SELECT 1").execute(&app.db).await?;
    let ping = start.elapsed().as_millis();
    let (version, size, started, connections, max_connections, hit, read): DbStats = sqlx::query_as(
        "SELECT current_setting('server_version'), pg_database_size(current_database()), pg_postmaster_start_time(),
                (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()),
                current_setting('max_connections')::int4,
                coalesce(blks_hit, 0), coalesce(blks_read, 0)
         FROM pg_stat_database WHERE datname = current_database()",
    )
    .fetch_one(&app.db)
    .await?;
    let tables: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT relname::text, n_live_tup, pg_total_relation_size(relid) FROM pg_stat_user_tables ORDER BY 3 DESC, 1 LIMIT 12",
    )
    .fetch_all(&app.db)
    .await?;
    let migration: Option<(i64, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT version, description, installed_on FROM _sqlx_migrations WHERE success ORDER BY version DESC LIMIT 1")
            .fetch_optional(&app.db)
            .await
            .unwrap_or(None);
    let hit_rate = sysinfo::percent(hit as u64, (hit + read) as u64);
    Ok(json!({
        "ping": ping,
        "version": version.split_whitespace().next().unwrap_or(&version),
        "size": bytes(size as u64),
        "uptime": duration_ko((Utc::now() - started).num_seconds().max(0) as u64),
        "connections": connections,
        "max_connections": max_connections,
        "hit_rate": if hit + read > 0 { format!("{hit_rate:.1}%") } else { "-".into() },
        "tables": tables.iter().map(|(name, rows, size)| json!({"name": name, "rows": crate::handlers::analytics::group(*rows), "size": bytes(*size as u64)})).collect::<Vec<_>>(),
        "migration": migration.map(|(v, d, at)| format!("{v:04} {d} ({})", kst(&at))),
    }))
}

fn check(name: &str, level: &str, value: String, note: &str) -> Json {
    json!({"name": name, "level": level, "value": value, "note": note})
}

/// Live host numbers (also the JSON of /admin/system/live/).
fn live_json(cores: usize) -> Json {
    let cpu = sysinfo::cpu_times();
    let load = sysinfo::load();
    let mem = sysinfo::memory();
    let temp = sysinfo::temperature_c();
    let freq = sysinfo::cpu_freq_mhz();
    let up = sysinfo::uptime_secs();
    json!({
        "cpu_total": cpu.map(|c| c.total),
        "cpu_idle": cpu.map(|c| c.idle),
        "load": load.map(|l| format!("{:.2} · {:.2} · {:.2}", l.one, l.five, l.fifteen)),
        "load_level": load.map(|l| level(l.five / cores as f64, 1.0, 2.0)),
        "tasks": load.map(|l| format!("실행 {} / 전체 {}", l.running, l.tasks)),
        "mem_percent": mem.map(|m| (m.percent() * 10.0).round() / 10.0),
        "mem": mem.map(|m| format!("{} / {}", bytes(m.used()), bytes(m.total))),
        "mem_level": mem.map(|m| level(m.percent(), 80.0, 90.0)),
        "swap": mem.map(|m| if m.swap_total == 0 { "없음".to_string() } else { format!("{} / {}", bytes(m.swap_used()), bytes(m.swap_total)) }),
        "temp": temp.map(|t| (t * 10.0).round() / 10.0),
        "temp_level": temp.map(|t| level(t, 70.0, 80.0)),
        "freq": freq.map(|(cur, max)| match max { Some(max) => format!("{cur:.0} / {max:.0} MHz"), None => format!("{cur:.0} MHz") }),
        "uptime": up.map(|s| duration_ko(s as u64)),
        "time": Utc::now().with_timezone(&chrono_tz::Asia::Seoul).format("%H:%M:%S").to_string(),
    })
}

pub async fn live(_app: &Shared, _req: Req) -> HandlerResult {
    let cores = sysinfo::host_info().cores;
    Ok(json_response(&live_json(cores)))
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    let hours = req.get("hours").and_then(|h| h.parse::<i32>().ok()).filter(|h| PERIODS.iter().any(|p| p.0 == *h)).unwrap_or(DEFAULT_HOURS);
    let bucket = PERIODS.iter().find(|p| p.0 == hours).map(|p| p.2).unwrap_or(300);
    let host = sysinfo::host_info();

    let (cpu, nginx, grafana, tls, db, jobs, history) = tokio::join!(
        sysinfo::cpu_percent(Duration::from_millis(300)),
        reach(NGINX),
        reach(GRAFANA),
        tls_check(&app.config.site_url),
        database(app),
        jobs(app),
        history(app, hours, bucket, host.cores),
    );
    let db = db.map_err(|e| e.to_string());
    let jobs = jobs?;
    let history = history?;
    let live = live_json(host.cores);
    let mem = sysinfo::memory();
    let temp = sysinfo::temperature_c();
    let load = sysinfo::load();
    let undervoltage = sysinfo::undervoltage();
    let process = sysinfo::process();
    let net = sysinfo::container_net();
    let disks =
        sysinfo::disks(&[("시스템·도커", Path::new("/")), ("업로드 파일", &app.config.media_dir), ("DB 백업", &app.config.backup_dir)]);
    let last_sample: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT taken_at FROM server_metric ORDER BY taken_at DESC LIMIT 1").fetch_optional(&app.db).await?;
    let backups = backups(&app.config.backup_dir);

    // Checks, worst first in the summary.
    let mut checks: Vec<Json> = Vec::new();
    match temp {
        Some(t) => checks.push(check("SoC 온도", level(t, 70.0, 80.0), format!("{t:.1}°C"), "80°C부터 CPU 속도를 낮춥니다(스로틀링).")),
        None => checks.push(check("SoC 온도", "unknown", "읽을 수 없음".into(), "/sys/class/thermal 센서가 없습니다.")),
    }
    if let Some(u) = undervoltage {
        checks.push(if u {
            check("전원", "error", "저전압 감지".into(), "어댑터나 케이블이 전류를 충분히 주지 못합니다. SD 카드 손상 위험이 있습니다.")
        } else {
            check("전원", "ok", "정상".into(), "")
        });
    }
    if let Some(l) = load {
        let per_core = l.five / host.cores as f64;
        checks.push(check(
            "CPU 부하",
            level(per_core, 1.0, 2.0),
            format!("{:.2} (코어 {}개)", l.five, host.cores),
            "5분 평균 부하가 코어 수를 넘으면 대기 작업이 쌓입니다.",
        ));
    }
    if let Some(m) = mem {
        checks.push(check("메모리", level(m.percent(), 80.0, 90.0), format!("{:.0}%", m.percent()), ""));
        if m.swap_total > 0 {
            let p = sysinfo::percent(m.swap_used(), m.swap_total);
            checks.push(check("스왑", level(p, 50.0, 80.0), format!("{p:.0}%"), "스왑을 많이 쓰면 SD 카드 쓰기가 늘고 느려집니다."));
        }
    }
    for d in &disks {
        checks.push(check(
            &format!("디스크 ({})", d.label),
            level(d.percent(), 80.0, 90.0),
            format!("{:.0}%, 남은 공간 {}", d.percent(), bytes(d.available)),
            "",
        ));
    }
    let service = |name: &str, r: &Result<u128, String>| match r {
        Ok(ms) => check(name, "ok", format!("응답 {ms}ms"), ""),
        Err(e) => check(name, "error", e.clone(), ""),
    };
    checks.push(match &db {
        Ok(d) => check("PostgreSQL", "ok", format!("응답 {}ms", d["ping"]), ""),
        Err(e) => check("PostgreSQL", "error", crate::util::truncate_chars(e, 120), ""),
    });
    checks.push(service("Nginx", &nginx));
    checks.push(service("Grafana", &grafana));
    checks.push(match &last_sample {
        Some((at,)) => {
            let mins = (Utc::now() - *at).num_minutes();
            check(
                "스케줄러",
                if mins <= 12 {
                    "ok"
                } else if mins <= 30 {
                    "warn"
                } else {
                    "error"
                },
                format!("마지막 기록 {}", ago(at)),
                "5분마다 서버 상태를 기록합니다. 기록이 멈추면 scheduler 컨테이너를 확인하세요.",
            )
        }
        None => check("스케줄러", "unknown", "기록 없음".into(), "배포 뒤 첫 기록은 5분 안에 생깁니다."),
    });
    let failing = jobs.iter().filter(|j| j["level"] == "error").count();
    let late = jobs.iter().filter(|j| j["level"] == "warn").count();
    checks.push(check(
        "데이터 수집 작업",
        if failing > 0 {
            "error"
        } else if late > 0 {
            "warn"
        } else {
            "ok"
        },
        if failing + late == 0 { format!("{}개 정상", jobs.len()) } else { format!("실패 {failing}, 지연 {late}") },
        "",
    ));
    checks.push(match &tls {
        Ok((days, date)) => check(
            "HTTPS 인증서",
            if *days < 14 {
                "error"
            } else if *days < 30 {
                "warn"
            } else {
                "ok"
            },
            format!("{days}일 남음 ({date})"),
            "certbot이 만료 30일 전부터 자동 갱신합니다. 30일 아래로 내려가면 갱신이 실패하고 있는 것입니다.",
        ),
        Err(e) => check("HTTPS 인증서", "unknown", e.clone(), ""),
    });
    checks.push(match &backups {
        None => check("DB 백업", "unknown", "백업 폴더가 연결되지 않음".into(), ""),
        Some(list) => match list.first() {
            None => check("DB 백업", "warn", "백업 파일 없음".into(), ""),
            Some(b) => {
                let days = (Utc::now() - b.modified).num_days();
                check(
                    "DB 백업",
                    if days > 14 {
                        "error"
                    } else if days > 7 {
                        "warn"
                    } else {
                        "ok"
                    },
                    format!("마지막 {}", ago(&b.modified)),
                    "백업은 배포할 때만 만들어집니다.",
                )
            }
        },
    });
    let find = |name: &str| checks.iter().find(|c| c["name"] == name).cloned();
    let (scheduler_check, power) = (find("스케줄러"), find("전원"));
    let problems: Vec<&Json> = checks.iter().filter(|c| c["level"] == "error" || c["level"] == "warn").collect();
    let overall = worst(checks.iter().filter_map(|c| c["level"].as_str()));

    let commit = BUILD_SHA.map(|sha| json!({"short": &sha[..sha.len().min(7)], "url": format!("{REPO_URL}/commit/{sha}")}));
    let pr = BUILD_PR.map(|n| json!({"number": n, "url": format!("{REPO_URL}/pull/{n}")}));
    let boot = sysinfo::uptime_secs().map(|s| kst(&(Utc::now() - chrono::Duration::seconds(s as i64))));

    render(
        app,
        &req,
        "admin/system.html",
        json!({
            "overall": overall,
            "problems": problems,
            "scheduler": scheduler_check,
            "power": power,
            "live": live,
            "cpu_now": cpu.map(|c| format!("{c:.0}")),
            "cpu_level": cpu.map(|c| level(c, 70.0, 90.0)),
            "host": {
                "model": if host.model.is_empty() { "알 수 없음".to_string() } else { host.model.clone() },
                "cores": host.cores,
                "arch": host.arch,
                "kernel": host.kernel,
                "boot": boot,
            },
            "disks": disks.iter().map(|d| json!({
                "label": d.label, "path": d.path, "used": bytes(d.used), "total": bytes(d.used + d.available),
                "available": bytes(d.available), "percent": format!("{:.0}", d.percent()), "level": level(d.percent(), 80.0, 90.0),
            })).collect::<Vec<_>>(),
            "web": {
                "running": process.running_secs.map(duration_ko),
                "rss": bytes(process.rss),
                "threads": process.threads,
                "net": net.map(|(rx, tx)| format!("받음 {} · 보냄 {}", bytes(rx), bytes(tx))),
                "commit": commit,
                "pr": pr,
            },
            "nginx": nginx.as_ref().ok().map(|ms| ms.to_string()),
            "nginx_error": nginx.err(),
            "grafana": grafana.as_ref().ok().map(|ms| ms.to_string()),
            "grafana_error": grafana.err(),
            "tls": tls.as_ref().ok().map(|(days, date)| json!({"days": days, "date": date})),
            "tls_error": tls.err(),
            "db": db.as_ref().ok(),
            "db_error": db.err(),
            "jobs": jobs,
            "history": history,
            "periods": PERIODS.iter().map(|(h, label, _)| json!({"hours": h, "label": label})).collect::<Vec<_>>(),
            "hours": hours,
            "backups": backups.as_ref().map(|list| json!({
                "count": list.len(),
                "total": bytes(list.iter().map(|b| b.size).sum()),
                "recent": list.iter().take(6).map(|b| json!({"name": b.name, "size": bytes(b.size), "when": format!("{} ({})", kst(&b.modified), ago(&b.modified))})).collect::<Vec<_>>(),
            })),
            "backup_dir": app.config.backup_dir.display().to_string(),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_and_levels() {
        assert_eq!(schedule_text(&[18]), "매일 03시");
        assert_eq!(schedule_text(&[1, 7, 18]), "매일 03·10·16시");
        assert_eq!(schedule_text(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 22, 23]), "하루 14회 (07~20시)");
        assert_eq!(schedule_text(&[]), "수동 실행");
        assert_eq!(level(85.0, 70.0, 80.0), "error");
        assert_eq!(level(75.0, 70.0, 80.0), "warn");
        assert_eq!(level(50.0, 70.0, 80.0), "ok");
        assert_eq!(worst(["ok", "unknown", "warn"]), "warn");
        assert_eq!(site_host("https://unluckystrike.com"), "unluckystrike.com");
        assert_eq!(site_host("http://localhost:8000/x"), "localhost");
    }

    #[test]
    fn chart_lines_break_on_gaps() {
        let points = [(0, Some(0.0)), (300, Some(50.0)), (600, None), (900, Some(100.0)), (3000, Some(100.0))];
        let lines = line_chart(&points, 0, 3600, 0.0, 100.0, 300);
        assert_eq!(lines, ["0.0,140.0 60.0,70.0", "180.0,0.0 181.5,0.0", "600.0,0.0 601.5,0.0"]);
    }
}
