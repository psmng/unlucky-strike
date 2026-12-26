//! Scheduler checks against a real PostgreSQL database: job locks, run
//! records, catch-up after crashes, and the apartment jobs' partial writes
//! and resume. No network calls.
//!
//! Uses TEST_DATABASE_URL like tests/site.rs (skipped without it) and resets
//! that database, so the two must not run at the same time on one database;
//! `cargo test` runs test files one after another.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use unluckystrike::jobs::apt_rent::{self, Rent};
use unluckystrike::jobs::apt_trade::{self, Trade};
use unluckystrike::jobs::gold;
use unluckystrike::jobs::lock::JobLock;
use unluckystrike::jobs::market_funds;
use unluckystrike::jobs::monitor::{RunError, run_recorded};
use unluckystrike::jobs::releases;
use unluckystrike::jobs::scheduler::{self, CRASHED, INTERRUPTED, Trigger};
use unluckystrike::{DbRole, MIGRATOR, config::Config, connect_as, jobs};

async fn sql(db: &PgPool, text: &'static str) {
    sqlx::raw_sql(text).execute(db).await.expect(text);
}

/// 금융투자협회 answers from a local server: both operations are saved, a
/// failing one keeps the other, and a second run updates in place.
async fn market_funds_are_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::{extract::Path, http::StatusCode, routing::get};
    let day = unluckystrike::util::today_kst().pred_opt().unwrap().format("%Y%m%d");
    let answer = |item: String| {
        format!(
            r#"{{"response":{{"header":{{"resultCode":"00"}},"body":{{"totalCount":1,"items":{{"item":[{{"basDt":"{day}",{item}}}]}}}}}}}}"#
        )
    };
    let deposit = answer(r#""invrDpsgAmt":"85012345678901""#.into());
    let credit = answer(r#""crdTrFingWhl":"27100000000000","crdTrLndrWhl":"5000000000","dpsgScrtMogFing":"24000000000000""#.into());
    let serve = async |credit: Option<String>| {
        let deposit = deposit.clone();
        let app = axum::Router::new().route(
            "/{operation}",
            get(move |Path(operation): Path<String>| async move {
                if operation == "getSecuritiesMarketTotalCapitalInfo" {
                    return (StatusCode::OK, deposit);
                }
                credit.map_or((StatusCode::FORBIDDEN, String::new()), |c| (StatusCode::OK, c))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    };
    let stored = async || -> Vec<(String, String)> {
        sqlx::query_as("SELECT metric::text, value::float8::text FROM projects_macroobservation WHERE metric LIKE 'mf%' ORDER BY metric")
            .fetch_all(db)
            .await
            .unwrap()
    };
    let error = market_funds::sync_from(&serve(None).await, db, http, "key").await.unwrap_err().to_string();
    assert!(error.contains("getGrantingOfCreditBalanceInfo") && error.contains("HTTP 403"), "{error}");
    assert_eq!(stored().await, [("mf_deposit".to_string(), "850123.46".to_string())]);
    let base = serve(Some(credit)).await;
    for _ in 0..2 {
        market_funds::sync_from(&base, db, http, "key").await.unwrap();
        let rows = stored().await;
        assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["850123.46", "271000", "240000", "50"]);
    }
    assert!(market_funds::sync_from(&base, db, http, "").await.is_err(), "no key");
}

/// The weekly price index from a local R-ONE: a first run collects everything
/// back to the first published week, later runs ask for older weeks once, a
/// broken backfill goes on where it stopped, and a new base replaces it all.
async fn price_index_goes_back(db: &PgPool, http: &reqwest::Client) {
    use axum::extract::{Path, Query, State};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use unluckystrike::jobs::price_index;

    #[derive(Default)]
    struct Board {
        base: f64,
        fail_before: String,
        asked: Vec<(String, String)>,
    }
    let board = Arc::new(Mutex::new(Board { base: 100.0, ..Default::default() }));
    // 2012 week 19 up to this year's week 10, 52 weeks a year. The area
    // "9" was dropped after 2015.
    let this_year = unluckystrike::util::today_kst().format("%Y").to_string().parse::<i32>().unwrap();
    let weeks: Vec<String> = (2012..=this_year)
        .flat_map(|y| (1..=52).map(move |w| format!("{y}{w:02}")))
        .filter(|w| *w >= "201219".to_string() && *w <= format!("{this_year}10"))
        .collect();
    let all = weeks.len() as i64;
    let answer = async move |State(board): State<Arc<Mutex<Board>>>, Path(op): Path<String>, Query(q): Query<HashMap<String, String>>| {
        if op == "SttsApiTbl.do" {
            return serde_json::json!({"SttsApiTbl": [{"head": []}, {"row": [
                {"STATBL_ID": "S", "STATBL_NM": "(주) 매매가격지수", "DTACYCLE_CD": "WK"},
                {"STATBL_ID": "J", "STATBL_NM": "(주) 전세가격지수", "DTACYCLE_CD": "WK"}]}]})
            .to_string();
        }
        let mut board = board.lock().unwrap();
        let end = q.get("END_WRTTIME").cloned().unwrap_or("999999".into());
        if q["pIndex"] == "1" {
            board.asked.push((q["STATBL_ID"].clone(), format!("{}-{end}", q["START_WRTTIME"])));
        }
        if q["START_WRTTIME"] < board.fail_before {
            return r#"{"RESULT": {"CODE": "ERROR-500"}}"#.into();
        }
        let rows: Vec<serde_json::Value> = weeks
            .iter()
            .enumerate()
            .filter(|(_, w)| **w >= q["START_WRTTIME"] && **w <= end)
            .flat_map(|(i, w)| {
                let row = |id: &str, name: &str| {
                    serde_json::json!({"WRTTIME_IDTFR_ID": w, "WRTTIME_DESC": "", "CLS_ID": id, "CLS_NM": name, "CLS_FULLNM": name,
                                       "ITM_NM": "지수", "DTA_VAL": board.base * (1.0 + i as f64 / 1000.0)})
                };
                let dropped = (w.as_str() < "201601").then(|| row("9", "옛 지역"));
                [Some(row("1", "전국")), Some(row("2", "서울")), dropped].into_iter().flatten()
            })
            .collect();
        let page: usize = q["pIndex"].parse().unwrap();
        let rows: Vec<_> = rows.into_iter().skip((page - 1) * 1000).take(1000).collect();
        if rows.is_empty() {
            return r#"{"RESULT": {"CODE": "INFO-200"}}"#.into();
        }
        serde_json::json!({"SttsApiTblData": [{"head": []}, {"row": rows}]}).to_string()
    };
    let app = axum::Router::new().route("/{operation}", axum::routing::get(answer)).with_state(board.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let stored = async || -> (i64, String, i64, f64) {
        sqlx::query_as(
            "SELECT count(*), min(week)::text, count(DISTINCT cls_id), min(value)::float8 FROM projects_priceindex WHERE kind = 'sale'",
        )
        .fetch_one(db)
        .await
        .unwrap()
    };
    sqlx::query("DELETE FROM projects_priceindex").execute(db).await.unwrap();

    // The API breaks down on the way back: what arrived stays, without a gap.
    board.lock().unwrap().fail_before = "201801".into();
    assert!(price_index::sync_from(&base, db, http, "key").await.is_err());
    let (count, first, ..) = stored().await;
    assert_eq!((count, first.as_str()), ((all - (6 * 52 - 18)) * 2, "201801"));
    // The next run goes on, down to the first week, without the dropped area.
    board.lock().unwrap().fail_before.clear();
    price_index::sync_from(&base, db, http, "key").await.unwrap();
    assert_eq!(stored().await, (all * 2, "201219".to_string(), 2, 100.0));
    // From then on one question per table finds nothing older.
    board.lock().unwrap().asked.clear();
    price_index::sync_from(&base, db, http, "key").await.unwrap();
    let asked = std::mem::take(&mut board.lock().unwrap().asked);
    let older: Vec<&str> = asked.iter().filter(|a| a.1.ends_with("-201218")).map(|a| a.0.as_str()).collect();
    assert_eq!((asked.len(), older), (4, vec!["S", "J"]), "{asked:?}");
    // A new base: every stored week is read again.
    board.lock().unwrap().base = 80.0;
    price_index::sync_from(&base, db, http, "key").await.unwrap();
    assert_eq!(stored().await, (all * 2, "201219".to_string(), 2, 80.0));
}

/// Releases of incoming from a local GitHub: stored without files first, then
/// completed; a release deleted there goes, and a failure keeps what is stored.
async fn releases_are_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::{http::StatusCode, routing::get};
    let serve = async |status: StatusCode, body: String| {
        let app = axum::Router::new().route("/repos/week-end-manufacture/incoming/releases", get(move || async move { (status, body) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    };
    let release = |tag: &str, day: u32, files: &[&str]| {
        let assets: Vec<_> = files
            .iter()
            .map(|f| {
                let url = format!("https://github.com/week-end-manufacture/incoming/releases/download/{tag}/{f}");
                serde_json::json!({"name": f, "size": 1000, "state": "uploaded", "browser_download_url": url})
            })
            .collect();
        serde_json::json!({"tag_name": tag, "published_at": format!("2026-12-{day}T00:00:00Z"), "body": "- change", "assets": assets})
    };
    let stored = async || -> Vec<(String, i32)> {
        sqlx::query_as("SELECT tag::text, jsonb_array_length(assets) FROM projects_softwarerelease ORDER BY published_at DESC")
            .fetch_all(db)
            .await
            .unwrap()
    };
    let rows = |list: &[(&str, i32)]| list.iter().map(|(t, n)| (t.to_string(), *n)).collect::<Vec<_>>();
    let first = serde_json::json!([release("2.0.0", 27, &[]), release("1.9.9", 26, &[]), release("1.2.1", 25, &["a.deb"])]);
    releases::sync_from(&serve(StatusCode::OK, first.to_string()).await, db, http).await.unwrap();
    assert_eq!(stored().await, rows(&[("2.0.0", 0), ("1.9.9", 0), ("1.2.1", 1)]));
    let second = serde_json::json!([release("2.0.0", 27, &["a.deb", "SHA256SUMS"]), release("1.2.1", 25, &["a.deb"])]);
    releases::sync_from(&serve(StatusCode::OK, second.to_string()).await, db, http).await.unwrap();
    let want = rows(&[("2.0.0", 2), ("1.2.1", 1)]);
    assert_eq!(stored().await, want);
    let error = releases::sync_from(&serve(StatusCode::FORBIDDEN, "rate limit".into()).await, db, http).await.unwrap_err();
    assert!(error.to_string().contains("HTTP 403"));
    assert!(releases::sync_from(&serve(StatusCode::OK, "[]".into()).await, db, http).await.is_err());
    assert_eq!(stored().await, want, "failures change nothing");
}

/// KRX gold answers from a local server: the 1kg bar is asked for and saved,
/// and an answer without the 활용신청 fails.
async fn gold_prices_are_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::{extract::Query, http::StatusCode, routing::get};
    let day = unluckystrike::util::today_kst().pred_opt().unwrap().format("%Y%m%d");
    let answer = format!(
        r#"{{"response":{{"header":{{"resultCode":"00"}},"body":{{"totalCount":1,"items":{{"item":[{{"basDt":"{day}","srtnCd":"04020000","clpr":"195540","hipr":"195800","lopr":"193200","trqu":"103290"}}]}}}}}}}}"#
    );
    let app = axum::Router::new().route(
        "/gold",
        get(move |Query(q): Query<std::collections::HashMap<String, String>>| async move {
            match (q["serviceKey"].as_str(), q["srtnCd"].as_str(), q["beginBasDt"].len()) {
                ("key", "04020000", 8) => (StatusCode::OK, answer),
                _ => (StatusCode::FORBIDDEN, "Forbidden".into()),
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/gold", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    assert!(gold::sync_from(&url, db, http, "other").await.unwrap_err().to_string().contains("HTTP 403"));
    assert!(gold::sync_from(&url, db, http, "").await.is_err(), "no key");
    for _ in 0..2 {
        gold::sync_from(&url, db, http, "key").await.unwrap();
        let rows: Vec<(String, f64)> =
            sqlx::query_as("SELECT metric::text, value::float8 FROM projects_macroobservation WHERE metric LIKE 'gk%' ORDER BY metric")
                .fetch_all(db)
                .await
                .unwrap();
        let want = [("gk_close", 195_540.0), ("gk_high", 195_800.0), ("gk_low", 193_200.0), ("gk_volume", 103_290.0)];
        assert_eq!(rows, want.map(|(m, v)| (m.to_string(), v)));
    }
}

/// World currency figures from a local server: a source that fails does not
/// hold up the others, and a revised file corrects, adds and drops rows
/// without touching the ones that stayed the same.
async fn world_data_is_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::{extract::Path, http::StatusCode, routing::get};
    use std::io::Write;
    use unluckystrike::world::{AREAS, DEBT_AREAS, FUTURES, POLICY_AREAS};
    let zipped = |csv: String| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("data.csv", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(csv.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    };
    let eer = |months: &str, values: &str| {
        let rows: Vec<String> = AREAS.iter().map(|a| format!("M,R,B,{},{values}", a.code)).collect();
        zipped(format!("FREQ,EER_TYPE,EER_BASKET,REF_AREA,{months}\n{}\n", rows.join("\n")))
    };
    let policy: Vec<String> = POLICY_AREAS.iter().map(|a| format!("D,{},1,1,1.5", a.0)).collect();
    let policy = zipped(format!("FREQ,REF_AREA,2026-12-17,2026-12-18,2026-12-21\n{}\n", policy.join("\n")));
    let prices: Vec<String> = AREAS.iter().map(|a| format!("Q,{0},R,628,101\nQ,{0},N,628,150", a.code)).collect();
    let prices = zipped(format!("FREQ,REF_AREA,VALUE,UNIT_MEASURE,2026-Q2\n{}\n", prices.join("\n")));
    let debt: Vec<String> = DEBT_AREAS.iter().map(|a| format!("Q,{},H,A,M,770,A,81", a.0)).collect();
    let debt = zipped(format!("FREQ,BORROWERS_CTY,TC_BORROWERS,TC_LENDERS,VALUATION,UNIT_TYPE,TC_ADJUST,2026-Q2\n{}\n", debt.join("\n")));
    let futures: Vec<String> = FUTURES
        .iter()
        .map(|f| {
            format!(
                r#"{{"report_date_as_yyyy_mm_dd":"2026-12-21T00:00:00.000","cftc_contract_market_code":"{}","noncomm_positions_long_all":"100","noncomm_positions_short_all":"250"}}"#,
                f.1
            )
        })
        .collect();
    let futures = format!("[{}]", futures.join(","));
    let serve = async |eer: Vec<u8>, policy: Option<Vec<u8>>| {
        let (futures, prices, debt) = (futures.clone(), prices.clone(), debt.clone());
        let app = axum::Router::new().route(
            "/{file}",
            get(move |Path(file): Path<String>| async move {
                let body = match file.as_str() {
                    "WS_EER_csv_col.zip" => Some(eer),
                    "WS_CBPOL_csv_col.zip" => policy,
                    "WS_SPP_csv_col.zip" => Some(prices),
                    "WS_TC_csv_col.zip" => Some(debt),
                    "cot" => Some(futures.into_bytes()),
                    _ => None,
                };
                body.map_or((StatusCode::NOT_FOUND, Vec::new()), |b| (StatusCode::OK, b))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    };
    let sync = async |base: String| jobs::world::sync_from(db, http, &base, &format!("{base}/cot")).await;
    let stored = async |metric: &str| -> Vec<(String, f64, bool)> {
        sqlx::query_as(
            "SELECT observed_on::text, value::float8, fetched_at < now() - interval '1 day' FROM projects_macroobservation
             WHERE metric = $1 ORDER BY observed_on",
        )
        .bind(metric)
        .fetch_all(db)
        .await
        .unwrap()
    };
    let row = |day: &str, value: f64, old: bool| (day.to_string(), value, old);

    let error = sync(serve(eer("2026-09,2026-10,2026-11", "90,91,92"), None).await).await.unwrap_err().to_string();
    assert_eq!(error, "BIS WS_CBPOL returned HTTP 404.");
    assert_eq!(stored("reer_kr").await.len(), 3);
    assert_eq!(stored("cot_jpy").await, [row("2026-12-21", -150.0, false)]);

    assert_eq!(stored("hpr_kr").await, [row("2026-04-01", 101.0, false)]);
    assert_eq!(stored("hhd_kr").await, [row("2026-04-01", 81.0, false)]);

    sql(db, "UPDATE projects_macroobservation SET fetched_at = now() - interval '2 days' WHERE metric LIKE 'reer%'").await;
    sync(serve(eer("2026-10,2026-11,2026-12", "91,92.5,93"), Some(policy)).await).await.unwrap();
    assert_eq!(stored("reer_kr").await, [row("2026-10-01", 91.0, true), row("2026-11-01", 92.5, false), row("2026-12-01", 93.0, false)]);
    assert_eq!(stored("pr_jp").await, [row("2026-12-17", 1.0, false), row("2026-12-21", 1.5, false)]);
    // A file without some economy changes nothing.
    let broken = zipped("FREQ,EER_TYPE,EER_BASKET,REF_AREA,2027-01\nM,R,B,KR,1\n".into());
    assert!(sync(serve(broken, None).await).await.unwrap_err().to_string().contains("has nothing for"));
    assert_eq!(stored("reer_kr").await.len(), 3);
}

/// Exchange rates from local servers: daily ones per date, weekly ones per
/// Sunday, old rows deleted once a source has filled its currencies, and an
/// outage in between goes on where it stopped.
async fn exchange_rates_are_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::{extract::Query, routing::get};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use unluckystrike::jobs::{fx, macro_data};

    let today = unluckystrike::util::today_kst();
    let ago = |days: i64| today - chrono::Duration::days(days);
    let old = "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
               SELECT m, current_date - d, 1, now() FROM UNNEST(ARRAY['fx_usd', 'fx_vnd', 'usd_krw']) m, UNNEST(ARRAY[3, 700]) d";
    sql(db, "DELETE FROM projects_macroobservation WHERE metric IN ('fx_usd', 'fx_vnd', 'usd_krw')").await;
    sql(db, old).await;
    // Every currency of the daily list, as in the live one.
    let units: Vec<&str> = unluckystrike::fx::CURRENCIES
        .iter()
        .filter_map(|c| match c.quote {
            unluckystrike::fx::Quote::Daily(unit) => Some(unit),
            unluckystrike::fx::Quote::Weekly => None,
        })
        .collect();
    let list = |rate: &str| {
        let rows: Vec<_> = units.iter().map(|u| serde_json::json!({"result": 1, "cur_unit": u, "deal_bas_r": rate})).collect();
        serde_json::Value::from(rows).to_string()
    };
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let serve = async |fail_from: Option<NaiveDate>| {
        let (log, list) = (asked.clone(), list("1,286.91"));
        let daily = move |Query(q): Query<HashMap<String, String>>| async move {
            let date = NaiveDate::parse_from_str(&q["searchdate"], "%Y%m%d").unwrap();
            log.lock().unwrap().push(q["searchdate"].clone());
            if fail_from.is_some_and(|from| date >= from) { r#"[{"result":4}]"#.to_string() } else { list }
        };
        let weekly = |Query(q): Query<HashMap<String, String>>| async move {
            let items: String = ["VND", "TWD", "PHP", "INR", "MNT", "RUB"]
                .iter()
                .map(|c| format!("<item><aplyBgnDt>{}</aplyBgnDt><currSgn>{c}</currSgn><fxrt>0.0513</fxrt></item>", q["aplyBgnDt"]))
                .collect();
            format!("<response><header><resultCode>00</resultCode></header><body><items>{items}</items></body></response>")
        };
        let app = axum::Router::new().route("/daily", get(daily)).route("/weekly", get(weekly));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        (format!("{base}/daily"), format!("{base}/weekly"))
    };
    let count = async |metric: &str, source: &str| -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM projects_macroobservation WHERE metric = $1 AND source = $2")
            .bind(metric)
            .bind(source)
            .fetch_one(db)
            .await
            .unwrap()
    };
    let keys = fx::Keys { kexim: "key", data_go_kr: "key" };

    // One missing key does not stop the other source.
    let (daily, weekly) = serve(Some(ago(100))).await;
    let error = fx::sync_from(&daily, &weekly, db, http, &fx::Keys { kexim: "", data_go_kr: "key" }).await.unwrap_err().to_string();
    assert!(error.contains("KOREAEXIM_API_KEY"), "{error}");
    assert_eq!((count("fx_vnd", "customs").await, count("fx_vnd", "").await), (105, 0));
    assert_eq!(count("fx_usd", "").await, 2, "kept until the new source has them all");

    // Cut off by the daily limit: what was read stays, and so do the old rows.
    let error = fx::sync_from(&daily, &weekly, db, http, &keys).await.unwrap_err().to_string();
    assert!(error.contains("daily request limit"), "{error}");
    let partial = count("fx_usd", "kexim").await;
    assert!(partial > 400 && count("fx_usd", "").await >= 1, "{partial}");
    assert!(macro_data::copy_rates(db, "fx_jpy_none", "usd_krw").await.unwrap().is_err());

    asked.lock().unwrap().clear();
    let (daily, weekly) = serve(None).await;
    fx::sync_from(&daily, &weekly, db, http, &keys).await.unwrap();
    let requests = asked.lock().unwrap().len();
    assert!((70..80).contains(&requests), "{requests} requests: only what was missing");
    assert_eq!(count("fx_usd", "").await, 0);
    assert_eq!(count("fx_usd", "kexim").await, count("fx_cny", "kexim").await);
    let value: f64 = sqlx::query_scalar("SELECT value::float8 FROM projects_macroobservation WHERE metric = 'fx_usd' LIMIT 1")
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(value, 1286.91);

    // The alert metric follows, old rows included.
    let copied = macro_data::copy_rates(db, "fx_usd", "usd_krw").await.unwrap().unwrap() as i64;
    assert_eq!((copied, count("usd_krw", "").await), (count("fx_usd", "kexim").await, 0));
    assert!(macro_data::copy_rates(db, "fx_usd", "usd_krw").await.unwrap().unwrap() < 30, "then only the last weeks");
}

/// Monthly foreign portfolio flows from a local ECOS, every run in full: the
/// Bank of Korea revises past months.
async fn foreign_flows_are_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::{extract::Path, routing::get};
    use unluckystrike::jobs::rates;
    let serve = async |stocks: &'static str| {
        let answer = move |Path(path): Path<String>| async move {
            assert!(path.starts_with("key/json/kr/1/1000/301Y013/M/2016"), "{path}");
            let value = if path.ends_with("/BOPF22100000") { stocks } else { "1454.1" };
            axum::Json(
                serde_json::json!({"StatisticSearch": {"row": [{"TIME": "202609", "DATA_VALUE": "-13735"}, {"TIME": "202610", "DATA_VALUE": value}]}}),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, axum::Router::new().route("/{*path}", get(answer))).await });
        base
    };
    let stored = async || -> Vec<(String, NaiveDate, f64)> {
        sqlx::query_as("SELECT metric::text, observed_on, value::float8 FROM projects_macroobservation WHERE metric LIKE 'ff!_%' ESCAPE '!' ORDER BY 1, 2")
            .fetch_all(db)
            .await
            .unwrap()
    };
    let today = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
    for stocks in ["-18851", "-18900.5"] {
        assert_eq!(rates::sync_foreign(&serve(stocks).await, db, http, "key", today).await.unwrap(), 4);
        let rows = stored().await;
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[3], ("ff_stocks".to_string(), NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), stocks.parse().unwrap()));
        assert_eq!(rows[1].0, "ff_bonds");
    }
}

/// Index closes from a local server replace the old rows.
async fn stock_indices_are_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::{extract::Query, routing::get};
    use std::collections::HashMap;
    use unluckystrike::jobs::stock_index;
    sql(
        db,
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at) VALUES
           ('mk_kospi', '2019-12-30', 2197.67, now())",
    )
    .await;
    let answer = |Query(q): Query<HashMap<String, String>>| async move {
        let (name, begin) = (&q["idxNm"], &q["beginBasDt"]);
        let items: Vec<_> = [("20201230", "2873.47"), ("20210104", "2944.45"), ("20210129", "2976.21")]
            .iter()
            .filter(|(day, _)| *day >= begin.as_str())
            .map(|(day, close)| serde_json::json!({"basDt": day, "idxNm": name, "clpr": close, "trPrc": "100000000", "lstgMrktTotAmt": "200000000"}))
            .collect();
        serde_json::json!({"response": {"header": {"resultCode": "00"}, "body": {"totalCount": items.len(), "items": {"item": items}}}})
            .to_string()
    };
    let app = axum::Router::new().route("/", get(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });

    assert!(stock_index::sync_from(&url, db, http, "").await.unwrap_err().to_string().contains("DATA_GO_KR_API_KEY"));
    stock_index::sync_from(&url, db, http, "key").await.unwrap();
    let rows: Vec<(String, String, f64, String)> = sqlx::query_as(
        "SELECT metric::text, observed_on::text, value::float8, source::text FROM projects_macroobservation
         WHERE metric LIKE 'mk_kospi%' ORDER BY metric, observed_on",
    )
    .fetch_all(db)
    .await
    .unwrap();
    let of = |metric: &str| -> Vec<(&str, f64)> { rows.iter().filter(|r| r.0 == metric).map(|r| (r.1.as_str(), r.2)).collect() };
    let closes = [("2020-12-30", 2873.47), ("2021-01-04", 2944.45), ("2021-01-29", 2976.21)];
    assert_eq!(of("mk_kospi"), closes);
    assert_eq!((of("mk_kospi_value").len(), of("mk_kospi_cap")[0].1), (3, 2.0));
}

/// Agency rows take the place of rows copied from FRED: the same days are
/// overwritten, the rest deleted, except one that an alert points at.
async fn agency_rows_replace_old_ones(db: &PgPool) {
    use unluckystrike::jobs::{agencies, us_feeds};
    sql(
        db,
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at) VALUES
           ('wti_oil', '2026-12-19', 57, now()), ('wti_oil', '2026-12-20', 58, now()), ('wti_oil', '2026-12-21', 59, now()),
           ('usd_krw', '2026-12-20', 1400, now());
         INSERT INTO projects_macroalertrule (metric, operator, threshold, is_active, created_at) VALUES ('wti_oil', 'above', 50, true, now());
         INSERT INTO projects_macroalertdelivery (rule_id, observation_id, delivered_at)
           SELECT r.id, o.id, now() FROM projects_macroalertrule r, projects_macroobservation o
           WHERE r.metric = 'wti_oil' AND o.metric = 'wti_oil' AND o.observed_on = '2026-12-19'",
    )
    .await;
    let answer = serde_json::json!({"response": {"total": "2", "data": [
        {"period": "2026-12-21", "series": "RWTC", "value": "59.5"}, {"period": "2026-12-22", "series": "RWTC", "value": "60"}]}});
    let points = agencies::parse_eia(answer.as_object().unwrap()).unwrap().remove(agencies::WTI).unwrap();
    us_feeds::store(db, "wti_oil", "eia", &points, true).await.unwrap();
    let rows: Vec<(String, f64, String)> = sqlx::query_as(
        "SELECT observed_on::text, value::float8, source::text FROM projects_macroobservation WHERE metric = 'wti_oil' ORDER BY observed_on",
    )
    .fetch_all(db)
    .await
    .unwrap();
    let want = [("2026-12-19", 57.0, ""), ("2026-12-21", 59.5, "eia"), ("2026-12-22", 60.0, "eia")];
    assert_eq!(rows, want.map(|(d, v, s)| (d.to_string(), v, s.to_string())));
    let (others,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM projects_macroobservation WHERE metric = 'usd_krw'").fetch_one(db).await.unwrap();
    assert_eq!(others, 1, "other metrics are left alone");
}

/// OpenDART answers from a local server: the final price, the result and a
/// withdrawal come from later filings, are read once, and survive a new run.
async fn ipo_outcomes_are_saved(db: &PgPool, http: &reqwest::Client) {
    use axum::extract::{Path, Query};
    use std::collections::HashMap;
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use unluckystrike::jobs::dart_calendar;

    let today = unluckystrike::util::today_kst();
    let ago = |days: i64| today - chrono::Duration::days(days);
    let receipt = |days: i64| format!("{}000001", ago(days).format("%Y%m%d"));
    let filing = |days: i64, corp: &str, class: &str, name: &str| serde_json::json!({"rcept_no": receipt(days), "corp_code": corp, "corp_cls": class, "report_nm": name});
    let list = serde_json::json!({"status": "000", "total_count": 6, "list": [
        filing(1, "00000001", "K", "증권발행실적보고서"),
        filing(6, "00000001", "E", "[발행조건확정]증권신고서(지분증권)"),
        filing(20, "00000001", "E", "증권신고서(지분증권)"),
        filing(2, "00000002", "E", "철회신고서"),
        filing(21, "00000002", "E", "증권신고서(지분증권)"),
        filing(3, "00000003", "K", "증권발행실적보고서"),
    ]})
    .to_string();
    let terms = |count: i64, price: i64| {
        format!(
            "<P>희망공모가액 8,000원 ~ 11,000원</P><TABLE><TR><TH>증권수량</TH><TH>모집(매출)가액</TH><TH>모집(매출)총액</TH></TR>
             <TR><TE>{count}</TE><TE>{price}</TE><TE>{}</TE></TR></TABLE>",
            count * price
        )
    };
    let result = "<TR><TD>일반투자자</TD><TE>500,000</TE><TE>25</TE><TE>31,646</TE><TE>20,689,110</TE><TE>1</TE><TE>93</TE><TE>31,646</TE><TE>500,000</TE><TE>3,000,000,000</TE><TE>25</TE></TR>";
    let texts = HashMap::from([(receipt(6), terms(2000, 6000)), (receipt(21), terms(1000, 8000)), (receipt(1), result.to_string())]);
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    let offering = move |corp: &str, days: i64, start: NaiveDate, end: NaiveDate| {
        let no = receipt(days);
        serde_json::json!({"status": "000", "group": [
            {"title": "일반사항", "list": [{"rcept_no": no, "corp_code": corp, "corp_name": format!("테스트{corp}"), "corp_cls": "E",
                "sbd": format!("{start} ~ {end}"), "pymd": "-", "sband": "-", "asand": "-"}]},
            {"title": "증권의종류", "list": [{"rcept_no": no, "stksen": "보통주", "stkcnt": "1,000", "fv": "500", "slprc": "8,000", "slta": "8,000,000", "slmthn": "일반공모"}]}
        ]})
        .to_string()
    };
    // Company 1 is in its last subscription day, company 2 has a week to go.
    let schedules = [offering("00000001", 20, ago(1), today), offering("00000002", 21, today, today + chrono::Duration::days(7))];
    let answer = move |Path(operation): Path<String>, Query(q): Query<HashMap<String, String>>| async move {
        match operation.as_str() {
            "list.json" => list.into_bytes(),
            "estkRs.json" => schedules[if q["corp_code"] == "00000001" { 0 } else { 1 }].clone().into_bytes(),
            _ => {
                log.lock().unwrap().push(q["rcept_no"].clone());
                let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
                zip.start_file(format!("{}.xml", q["rcept_no"]), zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(texts[&q["rcept_no"]].as_bytes()).unwrap();
                zip.finish().unwrap().into_inner()
            }
        }
    };
    let app = axum::Router::new().route("/{operation}", axum::routing::get(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });

    for round in 0..2 {
        dart_calendar::sync_from(&base, db, http, "key").await.unwrap();
        let rows: Vec<(String, Option<NaiveDate>, String, Option<i64>, Option<bool>, Option<f64>)> = sqlx::query_as(
            "SELECT corp_code, withdrawn_on, terms_receipt, (terms->>'price')::bigint, (terms->>'final')::boolean, (result->>'competition')::float8
             FROM projects_ipoevent ORDER BY corp_code",
        )
        .fetch_all(db)
        .await
        .unwrap();
        let day = |days: i64| format!("{}000001", ago(days).format("%Y%m%d"));
        assert_eq!(
            rows,
            [
                ("00000001".into(), None, day(6), Some(6000), Some(true), Some(41.38)),
                ("00000002".into(), Some(ago(2)), day(21), Some(8000), Some(false), None),
            ],
            "round {round}"
        );
        assert_eq!(asked.lock().unwrap().len(), 3, "each filing is read once, round {round}");
    }
}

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
    config.koreaexim_api_key = String::new();
    config.data_go_kr_api_key = String::new();
    let db = connect_as(&config, DbRole::Jobs).await.expect("db");
    sql(&db, "DROP SCHEMA public CASCADE; CREATE SCHEMA public").await;
    MIGRATOR.run(&db).await.expect("migrate");
    let http = jobs::http_client();
    let run = |job: &'static str| run_recorded(job, Trigger::Schedule, &db, &http, &config);

    market_funds_are_saved(&db, &http).await;
    gold_prices_are_saved(&db, &http).await;
    releases_are_saved(&db, &http).await;
    world_data_is_saved(&db, &http).await;
    agency_rows_replace_old_ones(&db).await;
    exchange_rates_are_saved(&db, &http).await;
    foreign_flows_are_saved(&db, &http).await;
    stock_indices_are_saved(&db, &http).await;
    price_index_goes_back(&db, &http).await;
    ipo_outcomes_are_saved(&db, &http).await;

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
                assert!(message.contains("KOREAEXIM_API_KEY") && message.contains("DATA_GO_KR_API_KEY"), "{message}");
                assert_eq!(failures, Some(n));
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(status(&db, "sync_exchange_rates").await.1, 2);

    // What a dead process left open is closed as crashed. A job that was
    // running at three crashes in a row is not caught up a fourth time.
    let yesterday = "now() - interval '30 hours'";
    for (job, crashes) in [("sync_analytics", 3), ("sync_gold_price", 2)] {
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
    assert!(missed.contains(&"sync_gold_price") && !missed.contains(&"sync_analytics"), "{missed:?}");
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
    let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
    let save = |trades: Vec<Trade>| {
        let db = db.clone();
        async move { apt_trade::save_month(&db, "11680", month, &trades, today).await.unwrap() }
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

    stored_months_equal_the_answers(&db).await;
    old_months_are_pruned(&db).await;
    new_deals_are_dated(&db).await;
}

/// Everything since the first published month (매매 2006-01, 전월세 2011-01) is
/// kept for the current districts, only the recent months for retired codes.
async fn old_months_are_pruned(db: &PgPool) {
    sql(db, "TRUNCATE projects_apttrade, projects_apttrade_month, projects_aptrent, projects_aptrent_month").await;
    sql(db, "UPDATE projects_region SET active = false WHERE code = '46150'").await;
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let today = day(2026, 12, 22);
    let (trade_months, rent_months) = (
        [day(2026, 12, 1), day(2025, 1, 1), day(2024, 12, 1), day(2006, 1, 1), day(2005, 12, 1)],
        [day(2026, 12, 1), day(2025, 12, 1), day(2025, 11, 1), day(2011, 1, 1), day(2010, 12, 1)],
    );
    for region in ["11680", "46150"] {
        for month in trade_months {
            apt_trade::save_month(db, region, month, &[Trade { deal_date: month, ..trade("은마", 1, 1) }], today).await.unwrap();
        }
        for month in rent_months {
            apt_rent::save_month(db, region, month, &[Rent { deal_date: month, ..rent("은마", 1, 1) }]).await.unwrap();
        }
    }
    apt_trade::prune(db, today).await.unwrap();
    apt_rent::prune(db, today).await.unwrap();
    for (table, column, months) in [
        ("projects_apttrade", "deal_date", trade_months),
        ("projects_apttrade_month", "deal_month", trade_months),
        ("projects_aptrent", "deal_date", rent_months),
        ("projects_aptrent_month", "deal_month", rent_months),
    ] {
        let left: Vec<(String, i64, NaiveDate)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT region_code, count(*), min({column}) FROM {table} GROUP BY 1 ORDER BY 1")))
                .fetch_all(db)
                .await
                .unwrap();
        assert_eq!(left, [("11680".to_string(), 4, months[3]), ("46150".to_string(), 2, months[1])], "{table}");
    }
}

/// A deal keeps the day it was first seen; what was there when a month was
/// first read has none, because nobody knows when it was reported.
async fn new_deals_are_dated(db: &PgPool) {
    sql(db, "TRUNCATE projects_apttrade, projects_apttrade_month").await;
    let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
    let save = async |month: NaiveDate, trades: &[Trade], today: NaiveDate| {
        apt_trade::save_month(db, "11680", month, trades, today).await.unwrap().expect("believed");
    };
    let seen = async |price: i32| -> Vec<Option<NaiveDate>> {
        sqlx::query_scalar("SELECT first_seen FROM projects_apttrade WHERE price = $1 ORDER BY first_seen NULLS FIRST")
            .bind(price)
            .fetch_all(db)
            .await
            .unwrap()
    };
    let november = d(11, 1);
    save(november, &[trade("은마", 1, 100)], d(11, 28)).await;
    assert_eq!(seen(100).await, [None], "first read of the month");

    save(november, &[trade("은마", 1, 100), trade("은마", 2, 200), trade("은마", 2, 200)], d(11, 29)).await;
    assert_eq!((seen(100).await, seen(200).await), (vec![None], vec![Some(d(11, 29)); 2]));

    // Cancelled, renamed, or with another floor, price or day: still the
    // same deal. One more next to them is new.
    let changed = [
        Trade { cancelled: true, ..trade("은마", 1, 100) },
        Trade { floor: Some(9), ..trade("은마", 2, 200) },
        trade("은마", 2, 250),
        trade("래미안", 3, 300),
    ];
    save(november, &changed, d(11, 30)).await;
    assert_eq!((seen(100).await, seen(200).await), (vec![None], vec![Some(d(11, 29))]));
    assert_eq!((seen(250).await, seen(300).await), (vec![Some(d(11, 29))], vec![Some(d(11, 30))]));
    let changed =
        [trade("은마", 1, 100), Trade { floor: Some(9), ..trade("은마아파트", 2, 200) }, trade("은마", 4, 250), trade("래미안", 3, 300)];
    save(november, &changed, d(12, 1)).await;
    assert_eq!((seen(100).await, seen(200).await), (vec![None], vec![Some(d(11, 29))]));
    assert_eq!((seen(250).await, seen(300).await), (vec![Some(d(11, 29))], vec![Some(d(11, 30))]));

    // A month that has just begun was not there yesterday, so its deals are
    // new. An older month read for the first time is history.
    save(d(12, 1), &[Trade { deal_date: d(12, 1), ..trade("은마", 1, 400) }], d(12, 2)).await;
    save(d(10, 1), &[Trade { deal_date: d(10, 1), ..trade("은마", 1, 500) }], d(12, 2)).await;
    assert_eq!((seen(400).await, seen(500).await), (vec![Some(d(12, 2))], vec![None]));
    // Nor is anything known about a district on its first day.
    apt_trade::save_month(db, "11650", d(12, 1), &[Trade { deal_date: d(12, 1), ..trade("은마", 1, 600) }], d(12, 2)).await.unwrap();
    assert_eq!(seen(600).await, [None]);
}

/// After every save the table holds exactly the rows of the answer, and the
/// month's statistics match them, however the answer changed: rows changed,
/// cancelled, added, removed, repeated and reordered at random.
async fn stored_months_equal_the_answers(db: &PgPool) {
    sql(db, "TRUNCATE projects_apttrade, projects_apttrade_month, projects_aptrent, projects_aptrent_month").await;
    let mut seed = 42u64;
    let mut random = move |below: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    let month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    // A neighbouring month and district must never change.
    for (region, m) in [("11680", month - chrono::Months::new(1)), ("11650", month)] {
        let t = Trade { deal_date: m, ..trade("이웃", 1, 1) };
        apt_trade::save_month(db, region, m, &[t], month).await.unwrap();
        apt_rent::save_month(db, region, m, &[Rent { deal_date: m, ..rent("이웃", 1, 1) }]).await.unwrap();
    }
    let (mut trades, mut rents): (Vec<Trade>, Vec<Rent>) = (vec![], vec![]);
    for round in 0..150 {
        for _ in 0..1 + random(12) {
            let (at, day, amount) = (random(trades.len() as u64 + 1) as usize, 1 + random(30) as u32, 1 + random(4) as i32);
            match random(6) {
                0 if trades.len() > 5 => {
                    trades.swap_remove(at.min(trades.len() - 1));
                    rents.swap_remove(at.min(rents.len() - 1));
                }
                1 if at < trades.len() => {
                    trades[at].cancelled = !trades[at].cancelled;
                    rents[at].renewal = !rents[at].renewal;
                }
                2 if at < trades.len() => {
                    trades[at].price += amount;
                    rents[at].pre_deposit = (amount > 2).then_some(amount);
                }
                3 if at < trades.len() => {
                    trades[at].floor = None;
                    rents[at].monthly_rent = amount - 1;
                }
                _ => {
                    // Few names, days and prices, so equal rows are common.
                    // 84.5 and 84.50 are the same area.
                    let area = ["84.5", "84.50", "59.9"][random(3) as usize];
                    trades.insert(at, Trade { area: area.parse().unwrap(), ..trade("은마", 1 + day % 3, amount) });
                    rents.insert(at, Rent { area: area.parse().unwrap(), ..rent("은마", 1 + day % 3, amount) });
                }
            }
        }
        apt_trade::save_month(db, "11680", month, &trades, month).await.unwrap().expect("believed");
        apt_rent::save_month(db, "11680", month, &rents).await.unwrap().expect("believed");

        let count = |rows: Vec<String>| {
            let mut rows = rows;
            rows.sort();
            rows
        };
        let stored: Vec<Trade> = sqlx::query_as("SELECT * FROM projects_apttrade WHERE region_code = '11680' AND deal_date >= $1")
            .bind(month)
            .fetch_all(db)
            .await
            .unwrap();
        let text = |t: &Trade| {
            format!(
                "{:?}",
                Trade { area: t.area.normalize(), apt_name: t.apt_name.clone(), dong: t.dong.clone(), jibun: t.jibun.clone(), ..*t }
            )
        };
        assert_eq!(count(stored.iter().map(text).collect()), count(trades.iter().map(text).collect()), "trades, round {round}");
        let stored: Vec<Rent> = sqlx::query_as("SELECT * FROM projects_aptrent WHERE region_code = '11680' AND deal_date >= $1")
            .bind(month)
            .fetch_all(db)
            .await
            .unwrap();
        let text = |r: &Rent| {
            format!(
                "{:?}",
                Rent {
                    area: r.area.normalize(),
                    apt_name: r.apt_name.clone(),
                    dong: r.dong.clone(),
                    jibun: r.jibun.clone(),
                    term: r.term.clone(),
                    ..*r
                }
            )
        };
        assert_eq!(count(stored.iter().map(text).collect()), count(rents.iter().map(text).collect()), "rents, round {round}");

        let wrong: (i64,) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM projects_apttrade_month m WHERE trades <> (SELECT count(*) FROM projects_apttrade t
                 WHERE t.region_code = m.region_code AND date_trunc('month', t.deal_date) = m.deal_month AND NOT cancelled))
               + (SELECT count(*) FROM projects_aptrent_month m WHERE (contracts, jeonse) <>
                 (SELECT count(*), count(*) FILTER (WHERE monthly_rent = 0) FROM projects_aptrent t
                  WHERE t.region_code = m.region_code AND date_trunc('month', t.deal_date) = m.deal_month))",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(wrong.0, 0, "statistics, round {round}");
    }
    let neighbours: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM projects_apttrade WHERE apt_name = '이웃'), (SELECT count(*) FROM projects_aptrent WHERE apt_name = '이웃')",
    )
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(neighbours, (2, 2));
}

fn rent(name: &str, day: u32, deposit: i32) -> Rent {
    Rent {
        deal_date: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
        apt_name: name.into(),
        dong: "대치동".into(),
        jibun: "316".into(),
        area: "84.43".parse().unwrap(),
        floor: Some(9),
        deposit,
        monthly_rent: 0,
        build_year: Some(1979),
        renewal: false,
        rr_used: false,
        pre_deposit: None,
        pre_monthly_rent: None,
        term: "26.11~28.11".into(),
    }
}

fn day(t: &Trade) -> u32 {
    use chrono::Datelike;
    t.deal_date.day()
}
