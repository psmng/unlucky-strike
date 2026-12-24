//! 주간 아파트 가격동향 job: 한국부동산원 R-ONE Open API (자유 이용,
//! 출처 표시 조건; key from reb.or.kr in `REB_API_KEY`) weekly apartment
//! 매매·전세 price indices for 전국, 시도, 권역 and 시군구 into
//! `projects_priceindex`, with the areas in `projects_priceindex_area`
//! matched to our 시군구 codes.
//!
//! R-ONE gives tables ids such as "T2441...". Instead of hard-coding them,
//! the job finds the weekly tables named "(주) 매매가격지수" and
//! "(주) 전세가격지수" in the table list on every run, so a renamed or
//! re-issued table is picked up. A run re-reads the last eight weeks (the board
//! revises recent weeks) and then goes back in time, a year at a time and
//! newest first, until the board has nothing older ([`backfill`]): the first
//! run after this was added collects everything since 2012, later ones ask
//! once and get no rows. Stored weeks are kept for good; when the board moves the index to a new base
//! date ([`rebased`]) all of them are read again, so a series never mixes
//! two bases.

use std::collections::{HashMap, HashSet};

use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::get_json;
use crate::handlers::realestate::{short_sido, sido_aliases};

const API: &str = "https://www.reb.or.kr/r-one/openapi";
const PAGE: usize = 1000;
/// Pages of one answer at most: far more than all weeks of all areas.
const MAX_PAGES: usize = 1000;
/// Weeks re-read on every run.
const REFRESH_WEEKS: i64 = 8;
/// A table seen for the first time starts with this many years.
const FIRST_YEARS: i32 = 2;

/// (kind, table name without spaces).
pub const TABLES: &[(&str, &str)] = &[("sale", "(주)매매가격지수"), ("jeonse", "(주)전세가격지수")];

/// Rows of an R-ONE answer, or its error message. `{"<root>": [{"head": ...}, {"row": [...]}]}`.
pub fn answer_rows<'a>(payload: &'a serde_json::Map<String, Value>, root: &str) -> Result<Vec<&'a Value>, String> {
    let Some(parts) = payload.get(root).and_then(|v| v.as_array()) else {
        let code = payload.get("RESULT").and_then(|r| r.get("CODE")).and_then(|c| c.as_str()).unwrap_or("");
        // INFO-200: no data for the query.
        if code == "INFO-200" {
            return Ok(Vec::new());
        }
        let safe: String = code.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(20).collect();
        return Err(format!("R-ONE returned status {}", if safe.is_empty() { "unknown" } else { &safe }));
    };
    Ok(parts.iter().filter_map(|p| p.get("row").and_then(|r| r.as_array())).flatten().collect())
}

fn text(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// Table id for each kind in a table list: weekly ("WK") tables whose name
/// is exactly the wanted one, or failing that the shortest weekly name that
/// contains it (e.g. a "(주) 매매가격지수_아파트" rename).
pub fn find_tables(list: &[&Value]) -> Vec<(&'static str, String)> {
    let weekly: Vec<(String, String)> = list
        .iter()
        .filter(|r| text(r, "DTACYCLE_CD").split(',').any(|c| c.trim() == "WK"))
        .map(|r| (text(r, "STATBL_ID"), text(r, "STATBL_NM").chars().filter(|c| !c.is_whitespace()).collect()))
        .filter(|(id, _)| !id.is_empty())
        .collect();
    TABLES
        .iter()
        .filter_map(|(kind, name)| {
            weekly
                .iter()
                .find(|(_, n)| n == name)
                .or_else(|| weekly.iter().filter(|(_, n)| n.contains(name) && !n.contains("변동")).min_by_key(|(_, n)| n.len()))
                .map(|(id, _)| (*kind, id.clone()))
        })
        .collect()
}

/// One weekly value.
#[derive(Debug, PartialEq)]
pub struct Obs {
    pub cls_id: String,
    pub name: String,
    pub full_name: String,
    pub week: String,
    pub week_label: String,
    pub value: Decimal,
}

pub fn parse_obs(rows: &[&Value]) -> Vec<Obs> {
    rows.iter()
        .filter(|r| !text(r, "ITM_NM").contains("변동"))
        .filter_map(|r| {
            let value = match r.get("DTA_VAL")? {
                Value::Number(n) => n.to_string().parse::<Decimal>().ok().or_else(|| Decimal::from_scientific(&n.to_string()).ok())?,
                Value::String(s) => s.trim().parse::<Decimal>().ok()?,
                _ => return None,
            };
            let week = text(r, "WRTTIME_IDTFR_ID");
            let cls_id = text(r, "CLS_ID");
            (week.len() == 6 && week.chars().all(|c| c.is_ascii_digit()) && !cls_id.is_empty()).then(|| Obs {
                full_name: crate::util::truncate_chars(&text(r, "CLS_FULLNM"), 200),
                name: crate::util::truncate_chars(&text(r, "CLS_NM"), 60),
                week_label: crate::util::truncate_chars(&text(r, "WRTTIME_DESC"), 40),
                value: value.round_dp(6),
                cls_id,
                week,
            })
        })
        .collect()
}

/// Short 시도 names R-ONE uses as path parts ("서울>도심권>종로구").
const SIDO: &[&str] = &[
    "서울",
    "부산",
    "대구",
    "인천",
    "광주",
    "대전",
    "울산",
    "세종",
    "경기",
    "강원",
    "충북",
    "충남",
    "전북",
    "전남",
    "경북",
    "경남",
    "제주",
    "전남광주",
];

/// Our 시군구 code for an R-ONE area path, if it is one. `regions` is
/// (code, 시도, name) with names like "수원시 장안구".
pub fn match_region(full_name: &str, regions: &[(String, String, String)]) -> Option<String> {
    let parts: Vec<&str> = full_name.split('>').map(str::trim).filter(|p| !p.is_empty()).collect();
    let last = *parts.last()?;
    // The deepest 시도 in the path ("전남광주>광주>광산구" -> 광주).
    let (si, sido) = parts.iter().enumerate().rev().find(|(_, p)| SIDO.contains(p))?;
    // A merged 시도 (전남광주통합특별시) still appears as its former 시도 (전남, 광주).
    let in_sido: Vec<&(String, String, String)> =
        regions.iter().filter(|r| short_sido(&r.1) == *sido || sido_aliases(&r.1).iter().any(|a| short_sido(a) == *sido)).collect();
    if si + 1 == parts.len() {
        // 세종 has no 시군구 below it: the 시도 row is the district.
        return (in_sido.len() == 1 && *sido == "세종").then(|| in_sido[0].0.clone());
    }
    let prev = parts[parts.len() - 2];
    let joined = format!("{prev} {last}");
    in_sido
        .iter()
        .find(|r| r.2 == joined)
        .or_else(|| in_sido.iter().find(|r| r.2 == last))
        .or_else(|| {
            // "수원장안구" style or a city written without 시.
            let flat: String = last.chars().filter(|c| !c.is_whitespace()).collect();
            in_sido.iter().find(|r| r.2.chars().filter(|c| !c.is_whitespace()).collect::<String>() == flat)
        })
        .map(|r| r.0.clone())
}

/// Whether `obs` are on another base than the `stored` values of the same
/// (area, week): half of them moved by more than 0.3%. A revision of recent
/// weeks is far smaller or touches few areas.
pub fn rebased(stored: &HashMap<(String, String), f64>, obs: &[Obs]) -> bool {
    let mut moved: Vec<f64> = obs
        .iter()
        .filter_map(|o| {
            let old = stored.get(&(o.cls_id.clone(), o.week.clone())).filter(|v| **v > 0.0)?;
            Some((o.value.to_string().parse::<f64>().ok()? / old - 1.0).abs())
        })
        .collect();
    moved.sort_by(f64::total_cmp);
    moved.get(moved.len() / 2).is_some_and(|median| *median > 0.003)
}

/// Values of `table` from week `start` on, up to and including week `end`.
async fn fetch(base: &str, http: &reqwest::Client, key: &str, table: &str, start: &str, end: Option<&str>) -> anyhow::Result<Vec<Obs>> {
    let mut out = Vec::new();
    for page in 1..=MAX_PAGES {
        let mut params = vec![
            ("KEY", key.to_string()),
            ("Type", "json".to_string()),
            ("pIndex", page.to_string()),
            ("pSize", PAGE.to_string()),
            ("STATBL_ID", table.to_string()),
            ("DTACYCLE_CD", "WK".to_string()),
            ("START_WRTTIME", start.to_string()),
        ];
        params.extend(end.map(|e| ("END_WRTTIME", e.to_string())));
        let payload = get_json(http, &format!("{base}/SttsApiTblData.do"), &params, "R-ONE").await.map_err(anyhow::Error::msg)?;
        let rows = answer_rows(&payload, "SttsApiTblData").map_err(anyhow::Error::msg)?;
        let n = rows.len();
        let mut obs = parse_obs(&rows);
        let read = obs.len();
        // Were `end` ever ignored, the newer weeks are not taken for old
        // ones, and a page of nothing else ends the reading.
        obs.retain(|o| end.is_none_or(|e| o.week.as_str() <= e));
        let past_end = read > 0 && obs.is_empty();
        out.extend(obs);
        if n < PAGE || past_end {
            return Ok(out);
        }
    }
    // Saving a part would leave a gap no later run fills.
    anyhow::bail!("R-ONE table {table} has more than {MAX_PAGES} pages from week {start}")
}

/// Upsert values, in one statement.
async fn save(db: impl sqlx::PgExecutor<'_>, kind: &str, obs: &[Obs]) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO projects_priceindex (kind, cls_id, week, week_label, value, fetched_at)
         SELECT $1, c, w, l, v, now() FROM UNNEST($2::text[], $3::text[], $4::text[], $5::numeric[]) AS t(c, w, l, v)
         ON CONFLICT (kind, cls_id, week) DO UPDATE SET week_label = EXCLUDED.week_label, value = EXCLUDED.value, fetched_at = now()",
    )
    .bind(kind)
    .bind(obs.iter().map(|o| o.cls_id.clone()).collect::<Vec<_>>())
    .bind(obs.iter().map(|o| o.week.clone()).collect::<Vec<_>>())
    .bind(obs.iter().map(|o| o.week_label.clone()).collect::<Vec<_>>())
    .bind(obs.iter().map(|o| o.value).collect::<Vec<_>>())
    .execute(db)
    .await?;
    Ok(())
}

/// The weeks before `first` in one request: from the first week of its year,
/// or the whole year before when it is that week. (start, end) ids.
fn year_before(first: &str) -> Option<(String, String)> {
    let (year, week): (i32, u32) = (first.get(..4)?.parse().ok()?, first.get(4..)?.parse().ok()?);
    Some(if week > 1 {
        (format!("{year}01"), format!("{year}{:02}", week - 1))
    } else {
        (format!("{}01", year - 1), format!("{}53", year - 1))
    })
}

/// Collect what the board has from before the first stored week, a year per
/// transaction and newest first, so a run cut off anywhere leaves no gap and
/// the next one goes on from there. Only `areas` that are still published:
/// a dropped district has no page and must not take over a current one.
async fn backfill(
    base: &str,
    db: &PgPool,
    http: &reqwest::Client,
    key: &str,
    kind: &str,
    table: &str,
    areas: &HashSet<String>,
) -> anyhow::Result<usize> {
    let mut saved = 0;
    loop {
        let first: (Option<String>,) =
            sqlx::query_as("SELECT min(week) FROM projects_priceindex WHERE kind = $1").bind(kind).fetch_one(db).await?;
        let Some((start, end)) = first.0.as_deref().and_then(year_before) else { return Ok(saved) };
        let mut obs = fetch(base, http, key, table, &start, Some(&end)).await?;
        obs.retain(|o| areas.contains(&o.cls_id));
        if obs.is_empty() {
            return Ok(saved);
        }
        save(db, kind, &obs).await?;
        saved += obs.len();
        println!("R-ONE {kind} table {table}: {} older value(s) from {start} to {end}.", obs.len());
    }
}

/// sync_price_index.
pub async fn sync(db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    sync_from(API, db, http, key).await
}

pub async fn sync_from(base: &str, db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    if key.is_empty() {
        anyhow::bail!("Missing required environment variable: REB_API_KEY");
    }
    let params = [("KEY", key.to_string()), ("Type", "json".to_string()), ("pIndex", "1".to_string()), ("pSize", PAGE.to_string())];
    let list = get_json(http, &format!("{base}/SttsApiTbl.do"), &params, "R-ONE").await.map_err(anyhow::Error::msg)?;
    let list = answer_rows(&list, "SttsApiTbl").map_err(anyhow::Error::msg)?;
    let tables = find_tables(&list);
    if tables.len() < TABLES.len() {
        anyhow::bail!("R-ONE weekly apartment tables not found among {} tables (found {:?})", list.len(), tables);
    }
    // Current districts only: a retired code (행정구역 change) has no data.
    let regions: Vec<(String, String, String)> =
        sqlx::query_as("SELECT code, sido, name FROM projects_region WHERE active").fetch_all(db).await?;
    let this_year: i32 = crate::util::today_kst().format("%Y").to_string().parse()?;
    let mut saved = 0;
    for (kind, table) in &tables {
        let start: Option<(String,)> = sqlx::query_as(
            "SELECT week FROM (SELECT DISTINCT week FROM projects_priceindex WHERE kind = $1) w ORDER BY week DESC OFFSET $2 LIMIT 1",
        )
        .bind(kind)
        .bind(REFRESH_WEEKS)
        .fetch_optional(db)
        .await?;
        let start = start.map(|s| s.0).unwrap_or_else(|| format!("{}01", this_year - FIRST_YEARS));
        let mut obs = fetch(base, http, key, table, &start, None).await?;
        let areas: HashSet<String> = obs.iter().map(|o| o.cls_id.clone()).collect();
        let stored: Vec<(String, String, f64)> =
            sqlx::query_as("SELECT cls_id, week, value::float8 FROM projects_priceindex WHERE kind = $1 AND week >= $2")
                .bind(kind)
                .bind(&start)
                .fetch_all(db)
                .await?;
        let stored: HashMap<(String, String), f64> = stored.into_iter().map(|(c, w, v)| ((c, w), v)).collect();
        let first: (Option<String>,) =
            sqlx::query_as("SELECT min(week) FROM projects_priceindex WHERE kind = $1").bind(kind).fetch_one(db).await?;
        if let Some(first) = first.0.filter(|_| rebased(&stored, &obs)) {
            println!("R-ONE {kind} table {table} has a new base: reading every week from {first} again.");
            obs = fetch(base, http, key, table, &first, None).await?;
            obs.retain(|o| areas.contains(&o.cls_id));
        }
        let mut tx = db.begin().await?;
        let mut order: Vec<&str> = Vec::new();
        for o in &obs {
            if !order.contains(&o.cls_id.as_str()) {
                order.push(&o.cls_id);
                sqlx::query(
                    "INSERT INTO projects_priceindex_area (cls_id, name, full_name, region_code, depth, sort_order, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, now())
                     ON CONFLICT (cls_id) DO UPDATE SET name = EXCLUDED.name, full_name = EXCLUDED.full_name,
                       region_code = EXCLUDED.region_code, depth = EXCLUDED.depth, sort_order = EXCLUDED.sort_order, updated_at = now()",
                )
                .bind(&o.cls_id)
                .bind(&o.name)
                .bind(&o.full_name)
                .bind(match_region(&o.full_name, &regions))
                .bind(o.full_name.matches('>').count() as i16)
                .bind(order.len() as i32)
                .execute(&mut *tx)
                .await?;
            }
        }
        save(&mut *tx, kind, &obs).await?;
        tx.commit().await?;
        saved += obs.len();
        println!("R-ONE {kind} table {table}: {} value(s) from week {start}.", obs.len());
        saved += backfill(base, db, http, key, kind, table, &areas).await?;
    }
    println!("Saved {saved} weekly apartment price index value(s).");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn steps_back_a_year() {
        let step = |w| year_before(w).unwrap();
        assert_eq!(step("202401"), ("202301".to_string(), "202353".to_string()));
        assert_eq!(step("201219"), ("201201".to_string(), "201218".to_string()));
        assert_eq!(year_before(""), None);
    }

    #[test]
    fn spots_a_new_index_base() {
        let obs = |values: [&str; 4]| -> Vec<Obs> {
            values
                .iter()
                .enumerate()
                .map(|(i, v)| Obs {
                    cls_id: i.to_string(),
                    name: String::new(),
                    full_name: String::new(),
                    week: "202649".into(),
                    week_label: String::new(),
                    value: v.parse().unwrap(),
                })
                .collect()
        };
        let stored: HashMap<(String, String), f64> =
            [101.5, 99.2, 104.0, 100.0].iter().enumerate().map(|(i, v)| ((i.to_string(), "202649".to_string()), *v)).collect();
        assert!(!rebased(&stored, &obs(["101.5", "99.2", "104.0", "100.0"])));
        assert!(!rebased(&stored, &obs(["101.51", "99.21", "104.01", "103.0"])), "small revisions and one corrected area");
        assert!(rebased(&stored, &obs(["97.6", "95.4", "100.0", "96.2"])));
        assert!(!rebased(&HashMap::new(), &obs(["1", "2", "3", "4"])), "nothing stored yet");
    }

    fn regions() -> Vec<(String, String, String)> {
        [
            ("11110", "서울특별시", "종로구"),
            ("11680", "서울특별시", "강남구"),
            ("41111", "경기도", "수원시 장안구"),
            ("41150", "경기도", "의정부시"),
            ("12150", "전남광주통합특별시", "순천시"),
            ("12210", "전남광주통합특별시", "동구"),
            ("12330", "전남광주통합특별시", "광산구"),
            ("26110", "부산광역시", "중구"),
            ("36110", "세종특별자치시", "세종시"),
        ]
        .iter()
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        .collect()
    }

    #[test]
    fn matches_area_paths_to_districts() {
        let r = regions();
        assert_eq!(match_region("서울>도심권>종로구", &r).as_deref(), Some("11110"));
        assert_eq!(match_region("서울>강남지역>동남권>강남구", &r).as_deref(), Some("11680"));
        assert_eq!(match_region("수도권>경기>경부1권>수원시>장안구", &r).as_deref(), Some("41111"));
        assert_eq!(match_region("경기>의정부시", &r).as_deref(), Some("41150"));
        // 전남광주통합특별시 (2026-07) under the survey's former 시도 names, or its own.
        assert_eq!(match_region("전남광주>광주>광산구", &r).as_deref(), Some("12330"));
        assert_eq!(match_region("광주>동구", &r).as_deref(), Some("12210"));
        assert_eq!(match_region("전남>순천시", &r).as_deref(), Some("12150"));
        assert_eq!(match_region("전남광주>순천시", &r).as_deref(), Some("12150"));
        assert_eq!(match_region("전남>여수시", &r), None);
        assert_eq!(match_region("세종", &r).as_deref(), Some("36110"));
        assert_eq!(match_region("부산>중구", &r).as_deref(), Some("26110"));
        // Aggregates are not districts.
        assert_eq!(match_region("서울", &r), None);
        assert_eq!(match_region("서울>도심권", &r), None);
        assert_eq!(match_region("전국", &r), None);
        assert_eq!(match_region("수도권", &r), None);
    }

    #[test]
    fn finds_weekly_tables_by_name() {
        let list = json!([
            {"STATBL_ID": "A_2024_00178", "STATBL_NM": "(월) 지역별 매매지수_아파트", "DTACYCLE_CD": "MM"},
            {"STATBL_ID": "T1", "STATBL_NM": "(주) 매매가격지수", "DTACYCLE_CD": "WK"},
            {"STATBL_ID": "T9", "STATBL_NM": "(주) 매매가격지수_규모별", "DTACYCLE_CD": "WK"},
            {"STATBL_ID": "T2", "STATBL_NM": "(주) 전세가격지수_아파트", "DTACYCLE_CD": "WK"},
            {"STATBL_ID": "T3", "STATBL_NM": "(주) 전세가격지수 변동률", "DTACYCLE_CD": "WK"},
        ]);
        let refs: Vec<&Value> = list.as_array().unwrap().iter().collect();
        assert_eq!(find_tables(&refs), vec![("sale", "T1".to_string()), ("jeonse", "T2".to_string())]);
    }

    #[test]
    fn parses_rone_rows() {
        // Shape of a real SttsApiTblData answer (monthly table; weekly ids are YYYYWW).
        let payload = json!({"SttsApiTblData": [
            {"head": [{"list_total_count": 3}, {"RESULT": {"CODE": "INFO-000", "MESSAGE": "정상 처리되었습니다."}}]},
            {"row": [
                {"STATBL_ID": "T1", "DTACYCLE_CD": "WK", "WRTTIME_IDTFR_ID": "202649", "CLS_ID": 500001, "CLS_NM": "전국", "ITM_ID": 100001,
                 "ITM_NM": "지수", "DTA_VAL": 101.56186976432, "UI_NM": "지수", "CLS_FULLNM": "전국", "WRTTIME_DESC": "2026년 49주"},
                {"STATBL_ID": "T1", "DTACYCLE_CD": "WK", "WRTTIME_IDTFR_ID": "202649", "CLS_ID": 510008, "CLS_NM": "도심권", "ITM_ID": 100001,
                 "ITM_NM": "지수", "DTA_VAL": 102.841913569288, "CLS_FULLNM": "서울>도심권", "WRTTIME_DESC": "2026년 49주"},
                {"STATBL_ID": "T1", "WRTTIME_IDTFR_ID": "2026", "CLS_ID": 1, "ITM_NM": "지수", "DTA_VAL": 1.0}
            ]}
        ]});
        let map = payload.as_object().unwrap();
        let rows = answer_rows(map, "SttsApiTblData").unwrap();
        let obs = parse_obs(&rows);
        assert_eq!(obs.len(), 2, "a bad period id is skipped");
        assert_eq!((obs[0].cls_id.as_str(), obs[0].week.as_str(), obs[0].value.to_string().as_str()), ("500001", "202649", "101.561870"));
        assert_eq!(obs[1].full_name, "서울>도심권");
        let empty = json!({"RESULT": {"CODE": "INFO-200", "MESSAGE": "해당하는 데이터가 없습니다."}});
        assert!(answer_rows(empty.as_object().unwrap(), "SttsApiTblData").unwrap().is_empty());
        let bad = json!({"RESULT": {"CODE": "ERROR-290", "MESSAGE": "인증키가 유효하지 않습니다."}});
        assert_eq!(answer_rows(bad.as_object().unwrap(), "SttsApiTblData").unwrap_err(), "R-ONE returned status ERROR-290");
    }
}
