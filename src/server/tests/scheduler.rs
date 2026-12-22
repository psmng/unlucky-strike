//! Scheduler checks against a real PostgreSQL database: job locks, run
//! records, catch-up after crashes, and the apartment jobs' partial writes
//! and resume. No network calls.
//!
//! Uses TEST_DATABASE_URL like tests/site.rs (skipped without it) and resets
//! that database, so the two must not run at the same time on one database;
//! `cargo test` runs test files one after another.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use unluckystrike::jobs::apt_trade::{self, Trade};
use unluckystrike::jobs::lock::JobLock;
use unluckystrike::jobs::monitor::{RunError, run_recorded};
use unluckystrike::jobs::scheduler::{self, CRASHED, INTERRUPTED, Trigger};
use unluckystrike::{DbRole, MIGRATOR, config::Config, connect_as, jobs};

async fn sql(db: &PgPool, text: &'static str) {
    sqlx::raw_sql(text).execute(db).await.expect(text);
}

/// (ok, failures, message) of a job's status.
async fn status(db: &PgPool, job: &str) -> (Option<bool>, i32, String) {
    sqlx::query_as("SELECT ok, failures, message FROM scheduler_job_status WHERE job = $1").bind(job).fetch_one(db).await.unwrap()
}

fn trade(name: &str, day: u32, price: i32) -> Trade {
    Trade {
        deal_date: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
        apt_name: name.into(),
        dong: "대치동".into(),
        jibun: "316".into(),
        area: "84.43".parse().unwrap(),
        floor: Some(9),
        price,
        build_year: Some(1979),
        cancelled: false,
        direct: false,
    }
}

#[tokio::test]
async fn scheduler_against_postgres() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else { return };
    let mut config = Config::from_env();
    config.database_url = url;
    config.ecos_api_key = String::new();
    let db = connect_as(&config, DbRole::Jobs).await.expect("db");
    sql(&db, "DROP SCHEMA public CASCADE; CREATE SCHEMA public").await;
    MIGRATOR.run(&db).await.expect("migrate");
    let http = jobs::http_client();
    let run = |job: &'static str| run_recorded(job, Trigger::Schedule, &db, &http, &config);

    // A lock is exclusive per job, and ends with its connection even when
    // nobody releases it (a cancelled or panicking run).
    let held = JobLock::acquire(&db, "sync_apt_complexes").await.unwrap().expect("free");
    assert!(JobLock::acquire(&db, "sync_apt_complexes").await.unwrap().is_none());
    assert!(JobLock::acquire(&db, "sync_lotto").await.unwrap().is_some(), "other jobs are not blocked");
    // A job locked by another process is neither run nor recorded.
    assert!(matches!(run("sync_apt_complexes").await, Err(RunError::Busy)));
    let recorded: (i64,) = sqlx::query_as("SELECT count(*) FROM scheduler_job_status").fetch_one(&db).await.unwrap();
    assert_eq!(recorded.0, 0);
    drop(held);
    for _ in 0..100 {
        if JobLock::acquire(&db, "sync_apt_complexes").await.unwrap().is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    // Success and failure are recorded; failures are counted for the backoff.
    run("sync_apt_complexes").await.expect("no data is fine");
    assert_eq!(status(&db, "sync_apt_complexes").await, (Some(true), 0, "완료".into()));
    for n in 1..=2 {
        match run("sync_exchange_rates").await {
            Err(RunError::Failed { message, failures }) => {
                assert_eq!((message.as_str(), failures), ("Missing required environment variable: ECOS_API_KEY", Some(n)));
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(status(&db, "sync_exchange_rates").await.1, 2);

    // What a dead process left open is closed as crashed. A job that was
    // running at three crashes in a row is not caught up a fourth time.
    let yesterday = "now() - interval '30 hours'";
    for (job, crashes) in [("sync_analytics", 3), ("sync_history_data", 2)] {
        let status = format!(
            "INSERT INTO scheduler_job_status (job, last_started_at, last_success_at) VALUES ('{job}', now() - interval '1 minute', {yesterday})"
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(status)).execute(&db).await.unwrap();
        for _ in 0..crashes {
            sqlx::query("INSERT INTO scheduler_job_run (job, started_at) VALUES ($1, now() - interval '1 minute')")
                .bind(job)
                .execute(&db)
                .await
                .unwrap();
        }
    }
    assert_eq!(scheduler::close_interrupted(&db, CRASHED).await.unwrap(), 2);
    assert_eq!(status(&db, "sync_analytics").await.2, CRASHED);
    let missed = scheduler::catch_up_jobs(&db, Utc::now()).await.unwrap();
    assert!(missed.contains(&"sync_history_data") && !missed.contains(&"sync_analytics"), "{missed:?}");
    // Ordinary restarts (deploys) never hold a job back.
    sqlx::query("UPDATE scheduler_job_run SET message = $1").bind(INTERRUPTED).execute(&db).await.unwrap();
    assert!(scheduler::catch_up_jobs(&db, Utc::now()).await.unwrap().contains(&"sync_analytics"));

    // The scheduler stops when asked, soon when nothing runs, and closes
    // the runs that are cut off.
    sql(&db, "UPDATE scheduler_job_status SET last_success_at = now(), last_finished_at = now(), ok = true").await;
    let stop = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        sql(&db, "UPDATE scheduler_job_status SET last_started_at = now() + interval '1 second', ok = NULL WHERE job = 'sync_analytics'")
            .await;
    };
    let started = std::time::Instant::now();
    scheduler::run(db.clone(), config.clone(), stop).await.expect("clean stop");
    assert!(started.elapsed().as_secs() < 5);
    assert_eq!(status(&db, "sync_analytics").await.2, INTERRUPTED);

    // Trades: an unchanged month writes nothing, a changed one only the
    // difference, and an empty answer does not wipe a month.
    let month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let mut trades: Vec<Trade> = (1..=20).map(|d| trade("은마", d, 250_000 + d as i32)).collect();
    trades.push(trade("은마", 1, 250_001)); // two equal deals
    let save = |trades: Vec<Trade>| {
        let db = db.clone();
        async move { apt_trade::save_month(&db, "11680", month, &trades).await.unwrap() }
    };
    let copy = |trades: &[Trade]| -> Vec<Trade> { trades.iter().map(|t| Trade { ..trade(&t.apt_name, day(t), t.price) }).collect() };
    let ids = async || -> Vec<(i64,)> { sqlx::query_as("SELECT id FROM projects_apttrade ORDER BY id").fetch_all(&db).await.unwrap() };
    assert_eq!(save(copy(&trades)).await, Some(21));
    let before = ids().await;
    trades.reverse();
    assert_eq!(save(copy(&trades)).await, Some(0));
    assert_eq!(ids().await, before, "rows are left alone");
    trades[0].price = 260_000;
    trades.push(trade("래미안", 5, 300_000));
    assert_eq!(save(copy(&trades)).await, Some(3), "one deal changed (out, in) and one added");
    assert_eq!(ids().await.len(), 22);
    assert_eq!(save(vec![]).await, None);
    assert_eq!(ids().await.len(), 22);
    let stats: (i32,) = sqlx::query_as("SELECT trades FROM projects_apttrade_month").fetch_one(&db).await.unwrap();
    assert_eq!(stats.0, 22);

    // Resume: months read since the last success belong to an unfinished run.
    let fetched: Vec<(String, NaiveDate, DateTime<Utc>)> =
        sqlx::query_as("SELECT region_code, deal_month, fetched_at FROM projects_apttrade_month").fetch_all(&db).await.unwrap();
    sql(&db, "INSERT INTO scheduler_job_status (job, last_started_at, last_success_at) VALUES ('sync_apt_trades', now(), now() - interval '23 hours')")
        .await;
    assert_eq!(apt_trade::resume(&db, "sync_apt_trades", &fetched).await.unwrap().len(), 1);
    sql(&db, "UPDATE scheduler_job_status SET last_success_at = now()").await;
    assert!(apt_trade::resume(&db, "sync_apt_trades", &fetched).await.unwrap().is_empty(), "a finished run starts over");
}

fn day(t: &Trade) -> u32 {
    use chrono::Datelike;
    t.deal_date.day()
}
