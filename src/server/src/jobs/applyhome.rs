//! 청약 job: APT 분양 and 무순위·잔여세대 notices from 한국부동산원 청약홈
//! (공공데이터포털 odcloud APIs, free to reuse), their per-type supply and
//! prices, and, once receipts start, the competition rates and winning
//! scores. Stored in `projects_aptsubscription`; pages read only that table.
//!
//! The first run backfills a year of notices; later runs re-read the last
//! 60 days so changed schedules are picked up.

use chrono::{Duration, NaiveDate};
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, PgPool};

use super::get_json;

const BASE: &str = "https://api.odcloud.kr/api";
const PER_PAGE: usize = 500;
/// Per-notice calls (types, competition, scores) per run.
const DETAIL_BUDGET: usize = 80;

/// One notice list endpoint.
struct Kind {
    category: &'static str,
    list: &'static str,
    models: &'static str,
}

const KINDS: &[Kind] = &[
    Kind {
        category: "apt",
        list: "ApplyhomeInfoDetailSvc/v1/getAPTLttotPblancDetail",
        models: "ApplyhomeInfoDetailSvc/v1/getAPTLttotPblancMdl",
    },
    Kind {
        category: "remndr",
        list: "ApplyhomeInfoDetailSvc/v1/getRemndrLttotPblancDetail",
        models: "ApplyhomeInfoDetailSvc/v1/getRemndrLttotPblancMdl",
    },
];
const COMPETITION: &str = "ApplyhomeInfoCmpetRtSvc/v1/getAPTLttotPblancCmpet";
const SCORES: &str = "ApplyhomeInfoCmpetRtSvc/v1/getAptLttotPblancScore";

/// A field as text: strings trimmed, numbers written out, null/missing "".
pub fn text(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// The first of `keys` that has a value (field names differ between
/// operations and API versions).
fn first(row: &Value, keys: &[&str]) -> String {
    keys.iter().map(|k| text(row, k)).find(|v| !v.is_empty()).unwrap_or_default()
}

/// First date in a field: "2026-12-15", "20261215" or a period
/// "2026-12-15 ~ 2026-12-16" (its start).
pub fn parse_day(value: &str) -> Option<NaiveDate> {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).take(8).collect();
    if digits.len() < 8 {
        return None;
    }
    NaiveDate::parse_from_str(&digits, "%Y%m%d").ok()
}

fn number(value: &str) -> Option<i64> {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit() || *c == '-').collect();
    digits.parse().ok()
}

/// "084.9800A" -> "84.98A" (area truncated, not rounded, as 청약홈 shows it).
pub fn house_type(value: &str) -> String {
    let split = value.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(value.len());
    let (num, rest) = value.split_at(split);
    match num.parse::<f64>() {
        Ok(n) => format!("{:.2}{}", (n * 100.0 + 1e-6).floor() / 100.0, rest.trim()),
        Err(_) => value.trim().to_string(),
    }
}

/// A notice as stored, from one list row.
#[derive(Debug, PartialEq)]
pub struct Notice {
    pub pblanc_no: String,
    pub house_manage_no: String,
    pub category: &'static str,
    pub house_name: String,
    pub area_name: String,
    pub address: String,
    pub house_kind: String,
    pub supply_kind: String,
    pub total_supply: Option<i64>,
    pub notice_date: Option<NaiveDate>,
    pub special: (Option<NaiveDate>, Option<NaiveDate>),
    pub receipt: (Option<NaiveDate>, Option<NaiveDate>),
    pub rank1_local: Option<NaiveDate>,
    pub rank1_other: Option<NaiveDate>,
    pub rank2_local: Option<NaiveDate>,
    pub winner_date: Option<NaiveDate>,
    pub contract: (Option<NaiveDate>, Option<NaiveDate>),
    pub move_in: String,
    pub builder: String,
    pub developer: String,
    pub phone: String,
    pub homepage: String,
    pub notice_url: String,
    pub flags: Value,
}

pub fn parse_notice(row: &Value, category: &'static str) -> Option<Notice> {
    let pblanc_no = text(row, "PBLANC_NO");
    let house_name = text(row, "HOUSE_NM");
    if pblanc_no.is_empty() || pblanc_no.len() > 20 || house_name.is_empty() {
        return None;
    }
    let day = |keys: &[&str]| parse_day(&first(row, keys));
    let mut flags = Map::new();
    for (key, label) in [
        ("SPECLT_RDN_EARTH_AT", "투기과열지구"),
        ("PARCPRC_ULS_AT", "분양가상한제"),
        ("IMPRMN_BSNS_AT", "정비사업"),
        ("PUBLIC_HOUSE_EARTH_AT", "공공주택지구"),
        ("LRSCL_BLDLND_AT", "대규모 택지개발지구"),
    ] {
        if text(row, key) == "Y" {
            flags.insert(label.to_string(), json!(true));
        }
    }
    if text(row, "MDAT_TRGET_AREA_SECD") == "Y" {
        flags.insert("조정대상지역".to_string(), json!(true));
    }
    let house_kind = if category == "apt" { first(row, &["HOUSE_DTL_SECD_NM", "HOUSE_SECD_NM"]) } else { text(row, "HOUSE_SECD_NM") };
    Some(Notice {
        house_manage_no: text(row, "HOUSE_MANAGE_NO"),
        category,
        house_name: crate::util::truncate_chars(&house_name, 200),
        area_name: crate::util::truncate_chars(&text(row, "SUBSCRPT_AREA_CODE_NM"), 20),
        address: crate::util::truncate_chars(&text(row, "HSSPLY_ADRES"), 300),
        house_kind: crate::util::truncate_chars(&house_kind, 50),
        supply_kind: crate::util::truncate_chars(&text(row, "RENT_SECD_NM"), 50),
        total_supply: number(&text(row, "TOT_SUPLY_HSHLDCO")),
        notice_date: day(&["RCRIT_PBLANC_DE"]),
        special: (day(&["SPSPLY_RCEPT_BGNDE"]), day(&["SPSPLY_RCEPT_ENDDE"])),
        receipt: (
            day(&["RCEPT_BGNDE", "SUBSCRPT_RCEPT_BGNDE", "GNRL_RCEPT_BGNDE"]),
            day(&["RCEPT_ENDDE", "SUBSCRPT_RCEPT_ENDDE", "GNRL_RCEPT_ENDDE"]),
        ),
        rank1_local: day(&["GNRL_RNK1_CRSPAREA_RCPTDE", "GNRL_RNK1_CRSPAREA_RCEPT_PD"]),
        rank1_other: day(&[
            "GNRL_RNK1_ETC_AREA_RCPTDE",
            "GNRL_RNK1_ETC_AREA_RCPTDE_PD",
            "GNRL_RNK1_ETC_GG_RCPTDE",
            "GNRL_RNK1_ETC_GG_RCPTDE_PD",
        ]),
        rank2_local: day(&["GNRL_RNK2_CRSPAREA_RCPTDE", "GNRL_RNK2_CRSPAREA_RCEPT_PD"]),
        winner_date: day(&["PRZWNER_PRESNATN_DE"]),
        contract: (day(&["CNTRCT_CNCLS_BGNDE"]), day(&["CNTRCT_CNCLS_ENDDE"])),
        move_in: text(row, "MVN_PREARNGE_YM").chars().filter(char::is_ascii_digit).take(6).collect(),
        builder: crate::util::truncate_chars(&text(row, "CNSTRCT_ENTRPS_NM"), 200),
        developer: crate::util::truncate_chars(&text(row, "BSNS_MBY_NM"), 200),
        phone: crate::util::truncate_chars(&text(row, "MDHS_TELNO"), 50),
        homepage: web_url(&text(row, "HMPG_ADRES")),
        notice_url: web_url(&text(row, "PBLANC_URL")),
        flags: Value::Object(flags),
        pblanc_no,
    })
}

/// An http(s) address from a field ("www.x.co.kr" gets https://), else "".
pub fn web_url(value: &str) -> String {
    let v = value.trim();
    if v.is_empty() || v.len() > 290 || v.contains(char::is_whitespace) || v.contains(['"', '<', '>']) {
        return String::new();
    }
    if v.starts_with("http://") || v.starts_with("https://") {
        v.to_string()
    } else if v.contains('.') {
        format!("https://{v}")
    } else {
        String::new()
    }
}

/// Rows of an odcloud answer that belong to one notice (when a filter is
/// ignored the answer may hold other notices too).
fn rows_for<'a>(payload: &'a Map<String, Value>, pblanc_no: &str) -> Vec<&'a Value> {
    data(payload).iter().filter(|r| text(r, "PBLANC_NO").is_empty() || text(r, "PBLANC_NO") == pblanc_no).collect()
}

fn data(payload: &Map<String, Value>) -> &[Value] {
    payload.get("data").and_then(|d| d.as_array()).map(Vec::as_slice).unwrap_or(&[])
}

/// 주택형별 공급: type, area, general and special supply, top price (만원).
pub fn parse_models(rows: &[&Value]) -> Value {
    Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "type": house_type(&first(r, &["HOUSE_TY", "TP"])),
                    "area": text(r, "SUPLY_AR"),
                    "general": number(&text(r, "SUPLY_HSHLDCO")),
                    "special": number(&text(r, "SPSPLY_HSHLDCO")),
                    "price": number(&first(r, &["LTTOT_TOP_AMOUNT", "SUPLY_AMOUNT"])),
                })
            })
            .collect(),
    )
}

/// 경쟁률: per type, rank and residence area, applications and the rate as
/// published ("12.5", "(△3)" for 3 units short, "-").
pub fn parse_competition(rows: &[&Value]) -> Value {
    Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "type": house_type(&text(r, "HOUSE_TY")),
                    "supply": number(&text(r, "SUPLY_HSHLDCO")),
                    "rank": text(r, "SUBSCRPT_RANK_CODE"),
                    "area": first(r, &["RESIDE_SENM", "RESIDE_SECD_NM"]),
                    "applications": number(&text(r, "REQ_CNT")),
                    "rate": text(r, "CMPET_RATE"),
                })
            })
            .collect(),
    )
}

/// 당첨 가점: per type and residence area, lowest / highest / average.
pub fn parse_scores(rows: &[&Value]) -> Value {
    Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "type": house_type(&text(r, "HOUSE_TY")),
                    "area": first(r, &["RESIDE_SENM", "RESIDE_SECD_NM"]),
                    "low": text(r, "LWET_SCORE"),
                    "high": text(r, "TOP_SCORE"),
                    "avg": text(r, "AVRG_SCORE"),
                })
            })
            .collect(),
    )
}

/// The key as given in the portal, decoded if the URL-encoded copy was pasted.
pub fn service_key(key: &str) -> String {
    if key.contains('%') { percent_encoding::percent_decode_str(key).decode_utf8_lossy().into_owned() } else { key.to_string() }
}

async fn call(http: &reqwest::Client, key: &str, path: &str, params: &[(&str, String)]) -> anyhow::Result<Map<String, Value>> {
    let mut query: Vec<(&str, String)> = vec![("serviceKey", key.to_string()), ("returnType", "JSON".into())];
    query.extend(params.iter().cloned());
    get_json(http, &format!("{BASE}/{path}"), &query, "청약홈").await.map_err(anyhow::Error::msg)
}

async fn upsert(db: &mut PgConnection, n: &Notice) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO projects_aptsubscription (pblanc_no, house_manage_no, category, house_name, area_name, address, house_kind,
           supply_kind, total_supply, notice_date, special_start, special_end, receipt_start, receipt_end, rank1_local, rank1_other,
           rank2_local, winner_date, contract_start, contract_end, move_in, builder, developer, phone, homepage, notice_url, flags, fetched_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27::jsonb, now())
         ON CONFLICT (pblanc_no) DO UPDATE SET house_manage_no = EXCLUDED.house_manage_no, category = EXCLUDED.category,
           house_name = EXCLUDED.house_name, area_name = EXCLUDED.area_name, address = EXCLUDED.address, house_kind = EXCLUDED.house_kind,
           supply_kind = EXCLUDED.supply_kind, total_supply = EXCLUDED.total_supply, notice_date = EXCLUDED.notice_date,
           special_start = EXCLUDED.special_start, special_end = EXCLUDED.special_end, receipt_start = EXCLUDED.receipt_start,
           receipt_end = EXCLUDED.receipt_end, rank1_local = EXCLUDED.rank1_local, rank1_other = EXCLUDED.rank1_other,
           rank2_local = EXCLUDED.rank2_local, winner_date = EXCLUDED.winner_date, contract_start = EXCLUDED.contract_start,
           contract_end = EXCLUDED.contract_end, move_in = EXCLUDED.move_in, builder = EXCLUDED.builder, developer = EXCLUDED.developer,
           phone = EXCLUDED.phone, homepage = EXCLUDED.homepage, notice_url = EXCLUDED.notice_url, flags = EXCLUDED.flags,
           fetched_at = EXCLUDED.fetched_at",
    )
    .bind(&n.pblanc_no)
    .bind(&n.house_manage_no)
    .bind(n.category)
    .bind(&n.house_name)
    .bind(&n.area_name)
    .bind(&n.address)
    .bind(&n.house_kind)
    .bind(&n.supply_kind)
    .bind(n.total_supply.and_then(|v| i32::try_from(v).ok()))
    .bind(n.notice_date)
    .bind(n.special.0)
    .bind(n.special.1)
    .bind(n.receipt.0)
    .bind(n.receipt.1)
    .bind(n.rank1_local)
    .bind(n.rank1_other)
    .bind(n.rank2_local)
    .bind(n.winner_date)
    .bind(n.contract.0)
    .bind(n.contract.1)
    .bind(&n.move_in)
    .bind(&n.builder)
    .bind(&n.developer)
    .bind(&n.phone)
    .bind(&n.homepage)
    .bind(&n.notice_url)
    .bind(n.flags.to_string())
    .execute(db)
    .await?;
    Ok(())
}

/// Every notice of one kind announced on or after `since`.
async fn sync_list(db: &PgPool, http: &reqwest::Client, key: &str, kind: &Kind, since: NaiveDate) -> anyhow::Result<usize> {
    let mut saved = 0;
    for page in 1..=40 {
        let payload = call(
            http,
            key,
            kind.list,
            &[("page", page.to_string()), ("perPage", PER_PAGE.to_string()), ("cond[RCRIT_PBLANC_DE::GTE]", since.to_string())],
        )
        .await?;
        let rows = data(&payload);
        // One commit (an SD card sync) per page, not per notice.
        let mut tx = db.begin().await?;
        for row in rows {
            // The filter is applied by the API; check again in case it is not.
            if let Some(n) = parse_notice(row, kind.category).filter(|n| n.notice_date.is_none_or(|d| d >= since)) {
                upsert(&mut tx, &n).await?;
                saved += 1;
            }
        }
        tx.commit().await?;
        let total = payload.get("matchCount").or_else(|| payload.get("totalCount")).and_then(Value::as_u64).unwrap_or(0) as usize;
        if rows.len() < PER_PAGE || page * PER_PAGE >= total {
            break;
        }
    }
    Ok(saved)
}

fn by_notice(house_manage_no: &str, pblanc_no: &str) -> Vec<(&'static str, String)> {
    vec![
        ("page", "1".into()),
        ("perPage", "300".into()),
        ("cond[HOUSE_MANAGE_NO::EQ]", house_manage_no.to_string()),
        ("cond[PBLANC_NO::EQ]", pblanc_no.to_string()),
    ]
}

/// sync_apt_subscriptions. Saves what succeeds; fails at the end if any
/// call failed, so the scheduler retries.
pub async fn sync(db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    if api_key.is_empty() {
        anyhow::bail!("Missing required environment variable: DATA_GO_KR_API_KEY");
    }
    let key = service_key(api_key);
    let today = crate::util::today_kst();
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM projects_aptsubscription").fetch_one(db).await?;
    let since = if count == 0 { today - Duration::days(365) } else { today - Duration::days(60) };
    let mut failures = Vec::new();
    let mut saved = 0;
    for kind in KINDS {
        match sync_list(db, http, &key, kind, since).await {
            Ok(n) => saved += n,
            Err(e) => failures.push(format!("{} list: {e}", kind.category)),
        }
    }

    // 주택형별 공급 for notices without them yet.
    let mut budget = DETAIL_BUDGET;
    let missing: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT pblanc_no, house_manage_no, category FROM projects_aptsubscription
         WHERE models IS NULL AND notice_date >= $1 ORDER BY notice_date DESC LIMIT $2",
    )
    .bind(today - Duration::days(400))
    .bind(budget as i64)
    .fetch_all(db)
    .await?;
    let mut models_saved = 0;
    for (pblanc_no, house_no, category) in missing {
        let Some(kind) = KINDS.iter().find(|k| k.category == category) else { continue };
        budget -= 1;
        match call(http, &key, kind.models, &by_notice(&house_no, &pblanc_no)).await {
            Ok(payload) => {
                let models = parse_models(&rows_for(&payload, &pblanc_no));
                sqlx::query("UPDATE projects_aptsubscription SET models = $2::jsonb WHERE pblanc_no = $1")
                    .bind(&pblanc_no)
                    .bind(models.to_string())
                    .execute(db)
                    .await?;
                models_saved += 1;
            }
            Err(e) => {
                failures.push(format!("models {pblanc_no}: {e}"));
                break;
            }
        }
    }

    // Competition rates and winning scores: from the first receipt day until
    // a few days after the winners are announced.
    let due: Vec<(String, String)> = sqlx::query_as(
        "SELECT pblanc_no, house_manage_no FROM projects_aptsubscription
         WHERE category = 'apt' AND receipt_start <= $1 AND notice_date >= $2
           AND (results_fetched_at IS NULL
                OR (results_fetched_at AT TIME ZONE 'Asia/Seoul')::date <= COALESCE(winner_date, receipt_end, receipt_start) + 3)
         ORDER BY receipt_start DESC LIMIT $3",
    )
    .bind(today)
    .bind(today - Duration::days(400))
    .bind((budget / 2) as i64)
    .fetch_all(db)
    .await?;
    let mut results_saved = 0;
    for (pblanc_no, house_no) in due {
        let fetched = async {
            let competition = call(http, &key, COMPETITION, &by_notice(&house_no, &pblanc_no)).await?;
            let scores = call(http, &key, SCORES, &by_notice(&house_no, &pblanc_no)).await?;
            anyhow::Ok((parse_competition(&rows_for(&competition, &pblanc_no)), parse_scores(&rows_for(&scores, &pblanc_no))))
        }
        .await;
        match fetched {
            Ok((competition, scores)) => {
                sqlx::query(
                    "UPDATE projects_aptsubscription SET competition = $2::jsonb, scores = $3::jsonb, results_fetched_at = now()
                     WHERE pblanc_no = $1",
                )
                .bind(&pblanc_no)
                .bind(competition.to_string())
                .bind(scores.to_string())
                .execute(db)
                .await?;
                results_saved += 1;
            }
            Err(e) => {
                failures.push(format!("results {pblanc_no}: {e}"));
                break;
            }
        }
    }
    println!("Saved {saved} 청약 notice(s), {models_saved} type list(s), {results_saved} competition result(s).");
    if !failures.is_empty() {
        anyhow::bail!("청약 sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dates_types_and_urls() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(parse_day("2026-12-15"), Some(d("2026-12-15")));
        assert_eq!(parse_day("20261215"), Some(d("2026-12-15")));
        assert_eq!(parse_day("2026-12-15 ~ 2026-12-16"), Some(d("2026-12-15")));
        assert_eq!(parse_day(""), None);
        assert_eq!(house_type("084.9800A"), "84.98A");
        assert_eq!(house_type("059.9973T"), "59.99T");
        assert_eq!(house_type("기타"), "기타");
        assert_eq!(web_url("www.raemian.co.kr"), "https://www.raemian.co.kr");
        assert_eq!(web_url("http://x.kr/a"), "http://x.kr/a");
        assert_eq!(web_url("javascript:alert(1)"), "");
        assert_eq!(service_key("ab%2Bcd%3D%3D"), "ab+cd==");
        assert_eq!(service_key("ab+cd=="), "ab+cd==");
    }

    #[test]
    fn parses_a_notice() {
        let row = json!({
            "HOUSE_MANAGE_NO": 2026000123, "PBLANC_NO": "2026000123", "HOUSE_NM": "테스트 자이", "SUBSCRPT_AREA_CODE_NM": "서울",
            "HSSPLY_ADRES": "서울특별시 강남구 개포동 1", "HOUSE_DTL_SECD_NM": "민영", "RENT_SECD_NM": "분양주택", "TOT_SUPLY_HSHLDCO": 120,
            "RCRIT_PBLANC_DE": "2026-12-01", "SPSPLY_RCEPT_BGNDE": "2026-12-08", "SPSPLY_RCEPT_ENDDE": "2026-12-08",
            "RCEPT_BGNDE": "2026-12-08", "RCEPT_ENDDE": "2026-12-10", "GNRL_RNK1_CRSPAREA_RCPTDE": "2026-12-09",
            "PRZWNER_PRESNATN_DE": "2026-12-16", "MVN_PREARNGE_YM": "202903", "HMPG_ADRES": "www.test.co.kr",
            "SPECLT_RDN_EARTH_AT": "Y", "MDAT_TRGET_AREA_SECD": "Y", "PARCPRC_ULS_AT": "N"
        });
        let n = parse_notice(&row, "apt").unwrap();
        assert_eq!((n.pblanc_no.as_str(), n.house_manage_no.as_str(), n.total_supply), ("2026000123", "2026000123", Some(120)));
        assert_eq!(n.receipt.1, NaiveDate::from_ymd_opt(2026, 12, 10));
        assert_eq!(n.rank1_local, NaiveDate::from_ymd_opt(2026, 12, 9));
        assert_eq!(n.move_in, "202903");
        assert_eq!(n.homepage, "https://www.test.co.kr");
        assert_eq!(n.flags, json!({"투기과열지구": true, "조정대상지역": true}));
        assert!(parse_notice(&json!({"HOUSE_NM": "x"}), "apt").is_none());
    }

    #[test]
    fn parses_types_competition_and_scores() {
        let payload = json!({"data": [
            {"PBLANC_NO": "1", "HOUSE_TY": "084.9800A", "SUPLY_AR": "112.5", "SUPLY_HSHLDCO": 40, "SPSPLY_HSHLDCO": "20", "LTTOT_TOP_AMOUNT": "125,000"},
            {"PBLANC_NO": "2", "HOUSE_TY": "059.0000A"}
        ]});
        let rows = rows_for(payload.as_object().unwrap(), "1");
        assert_eq!(rows.len(), 1);
        assert_eq!(parse_models(&rows), json!([{"type": "84.98A", "area": "112.5", "general": 40, "special": 20, "price": 125000}]));
        let comp = json!({"HOUSE_TY": "084.9800A", "SUPLY_HSHLDCO": "40", "SUBSCRPT_RANK_CODE": 1, "RESIDE_SENM": "해당지역", "REQ_CNT": "1234", "CMPET_RATE": "30.85"});
        assert_eq!(parse_competition(&[&comp])[0]["rate"], "30.85");
        assert_eq!(parse_competition(&[&comp])[0]["rank"], "1");
        let score = json!({"HOUSE_TY": "084.9800A", "RESIDE_SENM": "해당지역", "LWET_SCORE": "62", "TOP_SCORE": 74, "AVRG_SCORE": "65.3"});
        assert_eq!(parse_scores(&[&score])[0], json!({"type": "84.98A", "area": "해당지역", "low": "62", "high": "74", "avg": "65.3"}));
    }
}
