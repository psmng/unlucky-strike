//! Real estate pages, from tables filled by `jobs::applyhome` and
//! `jobs::apt_trade`:
//! - /projects/apt-subscription/ 아파트 청약 일정 and one page per notice
//! - /projects/apt-trade/ 아파트 실거래가 by 시군구 and one page per 시군구,
//!   매매 and 전월세 (`jobs::apt_rent`) together with the 전세가율 and the
//!   weekly 한국부동산원 price index (`handlers::priceindex`)

use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::fx::fmt_num;
use crate::jobs::apt_trade::month_start;
use crate::util::{KST, today_kst};

/// 만원 as Korean text: 125000 -> "12억 5,000", 9000 -> "9,000", 130000 -> "13억".
pub fn eok(manwon: i64) -> String {
    let (eok, rest) = (manwon / 10000, manwon % 10000);
    match (eok, rest) {
        (0, r) => fmt_num(r as f64, 0),
        (e, 0) => format!("{}억", fmt_num(e as f64, 0)),
        (e, r) => format!("{}억 {}", fmt_num(e as f64, 0), fmt_num(r as f64, 0)),
    }
}

/// 만원 as a sentence amount: "12억 5,000만원", "13억원", "9,000만원".
pub fn won_text(manwon: i64) -> String {
    if manwon >= 10000 && manwon % 10000 == 0 { format!("{}원", eok(manwon)) } else { format!("{}만원", eok(manwon)) }
}

fn kst(t: &DateTime<Utc>) -> String {
    t.with_timezone(&*KST).format("%Y-%m-%d %H:%M").to_string()
}

/// "202903" -> "2029년 3월".
fn year_month(text: &str) -> String {
    match (text.get(..4), text.get(4..6).and_then(|m| m.parse::<u32>().ok())) {
        (Some(y), Some(m)) if text.len() == 6 => format!("{y}년 {m}월"),
        _ => text.to_string(),
    }
}

// ---------------------------------------------------------------- 청약

#[derive(sqlx::FromRow)]
struct Sub {
    pblanc_no: String,
    category: String,
    house_name: String,
    area_name: String,
    address: String,
    house_kind: String,
    supply_kind: String,
    total_supply: Option<i32>,
    notice_date: Option<NaiveDate>,
    special_start: Option<NaiveDate>,
    special_end: Option<NaiveDate>,
    receipt_start: Option<NaiveDate>,
    receipt_end: Option<NaiveDate>,
    rank1_local: Option<NaiveDate>,
    rank1_other: Option<NaiveDate>,
    rank2_local: Option<NaiveDate>,
    winner_date: Option<NaiveDate>,
    contract_start: Option<NaiveDate>,
    contract_end: Option<NaiveDate>,
    move_in: String,
    builder: String,
    developer: String,
    phone: String,
    homepage: String,
    notice_url: String,
    flags: String,
    models: Option<String>,
    competition: Option<String>,
    scores: Option<String>,
    results_fetched_at: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
}

macro_rules! select_sub {
    ($rest:literal) => {
        concat!(
            "SELECT pblanc_no, category, house_name, area_name, address, house_kind, supply_kind, total_supply, notice_date,
             special_start, special_end, receipt_start, receipt_end, rank1_local, rank1_other, rank2_local, winner_date,
             contract_start, contract_end, move_in, builder, developer, phone, homepage, notice_url, flags::text AS flags,
             models::text AS models, competition::text AS competition, scores::text AS scores, results_fetched_at, fetched_at
             FROM projects_aptsubscription ",
            $rest
        )
    };
}

/// 접수 예정 / 접수 중 / 발표 대기 / 마감, with days until receipts start.
pub fn sub_status(
    first: Option<NaiveDate>,
    last: Option<NaiveDate>,
    winner: Option<NaiveDate>,
    today: NaiveDate,
) -> (&'static str, &'static str, Option<i64>) {
    match (first, last) {
        (Some(f), _) if today < f => ("upcoming", "접수 예정", Some((f - today).num_days())),
        (Some(_), Some(l)) if today <= l => ("open", "접수 중", None),
        _ if winner.is_some_and(|w| today <= w) => ("waiting", "당첨자 발표 예정", None),
        _ => ("closed", "마감", None),
    }
}

fn parse_json(text: &Option<String>) -> Value {
    text.as_deref().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null)
}

/// 1순위 applications over general supply ("평균 경쟁률"), and the lowest
/// winning score, from the stored results.
pub fn summary(models: &Value, competition: &Value, scores: &Value) -> (Option<f64>, Option<f64>) {
    let empty = Vec::new();
    let comp = competition.as_array().unwrap_or(&empty);
    let applications: i64 = comp.iter().filter(|r| r["rank"] == "1").filter_map(|r| r["applications"].as_i64()).sum();
    let supply: i64 = models.as_array().unwrap_or(&empty).iter().filter_map(|m| m["general"].as_i64()).sum();
    let rate = (applications > 0 && supply > 0).then(|| applications as f64 / supply as f64);
    let low = scores
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(|s| s["low"].as_str().and_then(|v| v.parse::<f64>().ok()))
        .filter(|v| *v > 0.0)
        .fold(None, |acc: Option<f64>, v| Some(acc.map_or(v, |a| a.min(v))));
    (rate, low)
}

fn day(d: Option<NaiveDate>) -> Option<String> {
    d.map(|d| d.to_string())
}

fn sub_view(s: &Sub, today: NaiveDate) -> Value {
    let first = s.special_start.or(s.receipt_start);
    let last = s.receipt_end.or(s.receipt_start).or(s.special_end);
    let (state, state_label, days) = sub_status(first, last, s.winner_date, today);
    let models = parse_json(&s.models);
    let competition = parse_json(&s.competition);
    let scores = parse_json(&s.scores);
    let (rate, low) = summary(&models, &competition, &scores);
    let prices: Vec<i64> =
        models.as_array().map(|m| m.iter().filter_map(|r| r["price"].as_i64()).filter(|p| *p > 0).collect()).unwrap_or_default();
    let price_range = match (prices.iter().min(), prices.iter().max()) {
        (Some(lo), Some(hi)) if lo == hi => Some(won_text(*lo)),
        (Some(lo), Some(hi)) => Some(format!("{}~{}", eok(*lo), won_text(*hi))),
        _ => None,
    };
    let models_view: Vec<Value> = models
        .as_array()
        .map(|m| {
            m.iter()
                .map(|r| {
                    json!({
                        "type": r["type"], "area": r["area"], "general": r["general"], "special": r["special"],
                        "price": r["price"].as_i64().filter(|p| *p > 0).map(eok),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let competition_view: Vec<Value> = competition
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    let rate = r["rate"].as_str().unwrap_or("");
                    json!({
                        "type": r["type"], "rank": r["rank"], "area": r["area"],
                        "supply": r["supply"].as_i64().map(|v| fmt_num(v as f64, 0)),
                        "applications": r["applications"].as_i64().map(|v| fmt_num(v as f64, 0)),
                        "rate": if rate.is_empty() { "-".to_string() } else { rate.to_string() },
                        "short": rate.contains('△'),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let scores_view: Vec<Value> = scores
        .as_array()
        .map(|rows| {
            rows.iter().filter(|r| r["low"].as_str().and_then(|v| v.parse::<f64>().ok()).is_some_and(|v| v > 0.0)).cloned().collect()
        })
        .unwrap_or_default();
    let flags: Vec<String> = serde_json::from_str::<serde_json::Map<String, Value>>(&s.flags)
        .map(|m| m.into_iter().filter(|(_, v)| v == &json!(true)).map(|(k, _)| k).collect())
        .unwrap_or_default();
    json!({
        "id": s.pblanc_no,
        "url": crate::routes::reverse("apt_subscription_detail", std::slice::from_ref(&s.pblanc_no)).unwrap_or_default(),
        "category": s.category,
        "kind_label": if s.category == "apt" { "APT 분양" } else { "무순위·잔여세대" },
        "name": s.house_name,
        "area": s.area_name,
        "address": s.address,
        "house_kind": s.house_kind,
        "supply_kind": s.supply_kind,
        "total_supply": s.total_supply,
        "notice": day(s.notice_date),
        "special_start": day(s.special_start),
        "special_end": day(s.special_end),
        "receipt_start": day(s.receipt_start),
        "receipt_end": day(s.receipt_end),
        "rank1_local": day(s.rank1_local),
        "rank1_other": day(s.rank1_other),
        "rank2_local": day(s.rank2_local),
        "first": day(first),
        "last": day(last),
        "winner": day(s.winner_date),
        "contract_start": day(s.contract_start),
        "contract_end": day(s.contract_end),
        "move_in": year_month(&s.move_in),
        "builder": s.builder,
        "developer": s.developer,
        "phone": phone_text(&s.phone),
        "homepage": s.homepage,
        "notice_url": if s.notice_url.is_empty() { "https://www.applyhome.co.kr/".to_string() } else { s.notice_url.clone() },
        "flags": flags,
        "state": state,
        "state_label": state_label,
        "days": days,
        "models": models_view,
        "competition": competition_view,
        "scores": scores_view,
        "rate": rate.map(|r| fmt_num(r, 2)),
        "low_score": low.map(|v| fmt_num(v, 0)),
        "price_range": price_range,
        "results_fetched": s.results_fetched_at.as_ref().map(kst),
        "fetched": kst(&s.fetched_at),
    })
}

/// 청약홈 공급지역 (`SUBSCRPT_AREA_CODE_NM`) with its URL slug, in 청약홈 order.
pub const AREAS: &[(&str, &str)] = &[
    ("seoul", "서울"),
    ("gyeonggi", "경기"),
    ("incheon", "인천"),
    ("busan", "부산"),
    ("daegu", "대구"),
    ("gwangju", "광주"),
    ("daejeon", "대전"),
    ("ulsan", "울산"),
    ("sejong", "세종"),
    ("gangwon", "강원"),
    ("chungbuk", "충북"),
    ("chungnam", "충남"),
    ("jeonbuk", "전북"),
    ("jeonnam", "전남"),
    ("gyeongbuk", "경북"),
    ("gyeongnam", "경남"),
    ("jeju", "제주"),
];

/// The area for a URL slug ("seoul" -> "서울").
pub fn area_by_slug(slug: &str) -> Option<&'static (&'static str, &'static str)> {
    AREAS.iter().find(|(s, _)| *s == slug)
}

fn area_url(slug: &str) -> String {
    // Area pages share the detail route; 청약 notice numbers are digits.
    crate::routes::reverse("apt_subscription_detail", &[slug.to_string()]).unwrap_or_default()
}

/// Open or upcoming notices of one area, for the finance hub.
pub async fn open_in_area(db: &sqlx::PgPool, area: &str, limit: i64) -> anyhow::Result<Vec<Value>> {
    let today = today_kst();
    let rows: Vec<Sub> = sqlx::query_as(select_sub!(
        "WHERE coalesce(receipt_end, receipt_start, special_end) >= $1 AND area_name = $2
         ORDER BY coalesce(special_start, receipt_start), house_name LIMIT $3"
    ))
    .bind(today)
    .bind(area)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(|s| sub_view(s, today)).collect())
}

pub async fn subscriptions(app: &Shared, req: Req) -> HandlerResult {
    subscriptions_page(app, req, None).await
}

/// /projects/apt-subscription/<area slug>/ (e.g. seoul).
pub async fn subscriptions_area(app: &Shared, req: Req, slug: &str) -> HandlerResult {
    let area = area_by_slug(slug).ok_or(AppError::NotFound)?;
    subscriptions_page(app, req, Some(area)).await
}

async fn subscriptions_page(app: &Shared, req: Req, area: Option<&(&str, &str)>) -> HandlerResult {
    let today = today_kst();
    let area_name = area.map(|a| a.1);
    let open: Vec<Sub> = sqlx::query_as(select_sub!(
        "WHERE coalesce(receipt_end, receipt_start, special_end) >= $1 AND ($2::text IS NULL OR area_name = $2)
         ORDER BY coalesce(special_start, receipt_start), house_name"
    ))
    .bind(today)
    .bind(area_name)
    .fetch_all(&app.db)
    .await?;
    let recent: Vec<Sub> = sqlx::query_as(select_sub!(
        "WHERE category = 'apt' AND coalesce(receipt_end, receipt_start) < $1 AND coalesce(receipt_end, receipt_start) >= $2
           AND ($3::text IS NULL OR area_name = $3)
         ORDER BY receipt_start DESC, house_name LIMIT 40"
    ))
    .bind(today)
    .bind(today - Duration::days(if area.is_some() { 365 } else { 90 }))
    .bind(area_name)
    .fetch_all(&app.db)
    .await?;
    let synced: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_aptsubscription HAVING max(fetched_at) IS NOT NULL")
            .fetch_optional(&app.db)
            .await?;
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT area_name, count(*) FROM projects_aptsubscription
         WHERE coalesce(receipt_end, receipt_start, special_end) >= $1 GROUP BY area_name",
    )
    .bind(today)
    .fetch_all(&app.db)
    .await?;
    let areas: Vec<Value> = AREAS
        .iter()
        .map(|(slug, name)| {
            let count = counts.iter().find(|(n, _)| n == name).map_or(0, |c| c.1);
            json!({"url": area_url(slug), "name": name, "count": count, "current": area_name == Some(*name)})
        })
        .collect();
    let views: Vec<Value> = open.iter().map(|s| sub_view(s, today)).collect();
    let (apt, remndr): (Vec<Value>, Vec<Value>) = views.into_iter().partition(|v| v["category"] == "apt");
    render(
        app,
        &req,
        "apt-subscription.html",
        json!({
            "area": area_name,
            "prefix": area_name.map(|a| format!("{a} ")).unwrap_or_default(),
            "areas": areas,
            "open": apt,
            "remndr": remndr,
            "recent": recent.iter().map(|s| sub_view(s, today)).collect::<Vec<_>>(),
            "synced_at": synced.map(|(t,)| kst(&t)),
            "has_key": !app.config.data_go_kr_api_key.is_empty(),
        }),
    )
    .await
}

/// The 시군구 of an address ("서울특별시 강남구 개포동 …"), from the region list.
/// A merged 시도's districts also match addresses under the former 시도
/// names ("전라남도 순천시 …" for 전남광주통합특별시 순천시).
pub fn region_of<'a>(address: &str, regions: &'a [(String, String, String)]) -> Option<&'a (String, String, String)> {
    // (region, length of the 시도 name the address starts with)
    let in_sido: Vec<(&(String, String, String), usize)> = regions
        .iter()
        .filter_map(|r| {
            std::iter::once(r.1.as_str()).chain(sido_aliases(&r.1).iter().copied()).find(|s| address.starts_with(s)).map(|s| (r, s.len()))
        })
        .collect();
    in_sido
        .iter()
        .filter(|(r, len)| {
            let rest = address[*len..].trim_start();
            rest.starts_with(&r.2) && rest[r.2.len()..].chars().next().is_none_or(char::is_whitespace)
        })
        .max_by_key(|(r, _)| r.2.len())
        .map(|(r, _)| *r)
        .or_else(|| (in_sido.len() == 1).then(|| in_sido[0].0))
}

async fn regions(app: &Shared) -> anyhow::Result<Vec<(String, String, String)>> {
    Ok(sqlx::query_as("SELECT code, sido, name FROM projects_region WHERE active ORDER BY code").fetch_all(&app.db).await?)
}

pub async fn subscription(app: &Shared, req: Req) -> HandlerResult {
    let id = req.route.param("pblanc_no").to_string();
    if area_by_slug(&id).is_some() {
        return subscriptions_area(app, req, &id).await;
    }
    if id.is_empty() || id.len() > 20 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(AppError::NotFound);
    }
    let today = today_kst();
    let row: Sub =
        sqlx::query_as(select_sub!("WHERE pblanc_no = $1")).bind(&id).fetch_optional(&app.db).await?.ok_or(AppError::NotFound)?;
    let others: Vec<Sub> = sqlx::query_as(select_sub!(
        "WHERE pblanc_no <> $1 AND coalesce(receipt_end, receipt_start, special_end) >= $2
         ORDER BY (area_name = $3) DESC, coalesce(special_start, receipt_start) LIMIT 8"
    ))
    .bind(&id)
    .bind(today)
    .bind(&row.area_name)
    .fetch_all(&app.db)
    .await?;
    let regions = regions(app).await?;
    let region = region_of(&row.address, &regions).map(|(code, sido, name)| {
        json!({"url": crate::routes::reverse("apt_trade_region", std::slice::from_ref(code)).unwrap_or_default(), "name": format!("{} {}", short_sido(sido), name)})
    });
    render(
        app,
        &req,
        "apt-subscription-detail.html",
        json!({
            "s": sub_view(&row, today),
            "others": others.iter().map(|s| sub_view(s, today)).collect::<Vec<_>>(),
            "region": region,
            "area_page": AREAS.iter().find(|(_, n)| *n == row.area_name).map(|(slug, n)| json!({"url": area_url(slug), "name": n})),
        }),
    )
    .await
}

// ---------------------------------------------------------------- 실거래가

/// "서울특별시" -> "서울", "충청북도" -> "충북"; unknown names unchanged.
pub fn short_sido(sido: &str) -> String {
    const MAP: &[(&str, &str)] = &[
        ("전남광주", "전남광주"),
        ("서울", "서울"),
        ("부산", "부산"),
        ("대구", "대구"),
        ("인천", "인천"),
        ("광주광역시", "광주"),
        ("대전", "대전"),
        ("울산", "울산"),
        ("세종", "세종"),
        ("경기", "경기"),
        ("강원", "강원"),
        ("충청북", "충북"),
        ("충청남", "충남"),
        ("전라북", "전북"),
        ("전북", "전북"),
        ("전라남", "전남"),
        ("경상북", "경북"),
        ("경상남", "경남"),
        ("제주", "제주"),
    ];
    MAP.iter().find(|(prefix, _)| sido.starts_with(prefix)).map(|(_, s)| s.to_string()).unwrap_or_else(|| sido.to_string())
}

/// Former 시도 names still used for a merged 시도: 청약 addresses written
/// before the merger and the 한국부동산원 weekly survey's area paths.
pub fn sido_aliases(sido: &str) -> &'static [&'static str] {
    if sido.starts_with("전남광주") { &["전라남도", "광주광역시"] } else { &[] }
}

/// Name of the 시도 row of the weekly price index for a district the survey
/// does not cover itself ("전남광주" splits back into 광주 구 and 전남 시군).
pub fn index_sido(sido: &str, name: &str) -> String {
    if sido.starts_with("전남광주") {
        return if name.ends_with('구') { "광주" } else { "전남" }.to_string();
    }
    short_sido(sido)
}

/// 시군구 codes retired by 행정구역 changes and the codes that took over their
/// area. The 국토교통부 실거래가 APIs answer a district's whole history,
/// months before the change included, under the new code only, so the old
/// code has no data: its page redirects (one successor) or links the new
/// districts (a split). `jobs::apt_trade::refresh_regions` logs retired codes
/// missing here; add them with the codes the 법정동코드 refresh brought in.
pub const REGION_SUCCESSORS: &[(&str, &[&str])] = &[
    // 2026-02-01 화성시 일반구 신설: 만세구, 효행구, 병점구, 동탄구.
    ("41590", &["41591", "41593", "41595", "41597"]),
    // 2026-07-01 인천 행정체제 개편: 중구·동구 -> 제물포구·영종구, 서구 -> 서해구·검단구.
    ("28110", &["28125", "28155"]),
    ("28140", &["28125"]),
    ("28260", &["28275", "28290"]),
    // 2026-07-01 전남광주통합특별시 출범: 광주 5개 구와 전남 22개 시군.
    ("29110", &["12210"]),
    ("29140", &["12240"]),
    ("29155", &["12270"]),
    ("29170", &["12300"]),
    ("29200", &["12330"]),
    ("46110", &["12110"]),
    ("46130", &["12130"]),
    ("46150", &["12150"]),
    ("46170", &["12170"]),
    ("46230", &["12190"]),
    ("46710", &["12710"]),
    ("46720", &["12720"]),
    ("46730", &["12730"]),
    ("46770", &["12740"]),
    ("46780", &["12750"]),
    ("46790", &["12760"]),
    ("46800", &["12770"]),
    ("46810", &["12780"]),
    ("46820", &["12790"]),
    ("46830", &["12800"]),
    ("46840", &["12810"]),
    ("46860", &["12820"]),
    ("46870", &["12830"]),
    ("46880", &["12840"]),
    ("46890", &["12850"]),
    ("46900", &["12860"]),
    ("46910", &["12870"]),
];

/// The codes that replaced a retired 시군구 code (empty for a current code).
pub fn successors(code: &str) -> &'static [&'static str] {
    REGION_SUCCESSORS.iter().find(|(old, _)| *old == code).map(|(_, new)| *new).unwrap_or(&[])
}

fn pyeong(area: f64) -> String {
    fmt_num(area / 3.3058, 1)
}

fn num(d: &Decimal) -> f64 {
    d.to_string().parse().unwrap_or(0.0)
}

type TradeRow = (NaiveDate, String, String, Decimal, Option<i16>, i32, Option<i16>, bool, bool);

fn trade_view(t: &TradeRow) -> Value {
    let (date, apt, dong, area, floor, price, built, cancelled, direct) = t;
    json!({
        "date": date.to_string(), "apt": apt, "dong": dong,
        "area": fmt_num(num(area), 2), "pyeong": pyeong(num(area)),
        "floor": floor, "price": eok(*price as i64), "built": built,
        "cancelled": cancelled, "direct": direct,
    })
}

fn month_label(d: NaiveDate) -> String {
    d.format("%Y.%m").to_string()
}

pub async fn trades_hub(app: &Shared, req: Req) -> HandlerResult {
    // 250 districts, monthly totals and the month's top prices over the
    // trade table: data the nightly jobs change, so built every 5 minutes at
    // most instead of on each view.
    static PAGE: crate::util::TtlCache<NaiveDate, Value> = crate::util::TtlCache::new(std::time::Duration::from_secs(300));
    let today = today_kst();
    let page = PAGE.get_or_load(today, || trades_hub_page(app, today)).await?;
    let mut page = (*page).clone();
    page["period"] = crate::handlers::priceindex::area_period(&app.db, req.get("area"), req.get("year")).await?;
    render(app, &req, "apt-trade.html", page).await
}

async fn trades_hub_page(app: &Shared, today: NaiveDate) -> anyhow::Result<Value> {
    let (this_month, last_month) = (month_start(today, 0), month_start(today, 1));
    #[allow(clippy::type_complexity)]
    let rows: Vec<(String, String, String, Option<i32>, Option<i32>, Option<i32>, Option<i32>, Option<i32>, Option<i32>, Option<Decimal>)> =
        sqlx::query_as(
            "SELECT r.code, r.sido, r.name, l.trades, l.median_price, l.median_pyeong_price, c.trades, j.jeonse, j.median_jeonse, r.jeonse_ratio
         FROM projects_region r
         LEFT JOIN projects_apttrade_month l ON l.region_code = r.code AND l.deal_month = $1
         LEFT JOIN projects_apttrade_month c ON c.region_code = r.code AND c.deal_month = $2
         LEFT JOIN projects_aptrent_month j ON j.region_code = r.code AND j.deal_month = $1
         WHERE r.active ORDER BY r.code",
        )
    .bind(last_month)
    .bind(this_month)
    .fetch_all(&app.db)
    .await?;
    let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
    for (code, sido, name, trades, median, per_pyeong, current, jeonse, median_jeonse, ratio) in &rows {
        let row = json!({
            "url": crate::routes::reverse("apt_trade_region", std::slice::from_ref(code)).unwrap_or_default(),
            "name": name,
            "trades": trades.map(|v| fmt_num(v as f64, 0)),
            "median": median.map(|v| eok(v as i64)),
            "per_pyeong": per_pyeong.map(|v| fmt_num(v as f64, 0)),
            "current": current.map(|v| fmt_num(v as f64, 0)),
            "jeonse": jeonse.filter(|n| *n > 0).map(|v| fmt_num(v as f64, 0)),
            "median_jeonse": median_jeonse.map(|v| eok(v as i64)),
            "ratio": ratio.as_ref().map(|r| fmt_num(num(r), 1)),
        });
        match groups.iter_mut().find(|(g, _)| g == sido) {
            Some((_, list)) => list.push(row),
            None => groups.push((sido.clone(), vec![row])),
        }
    }
    let monthly: Vec<(NaiveDate, i64, i64)> = sqlx::query_as(
        "SELECT m.deal_month, sum(m.trades)::int8, count(*) FROM projects_apttrade_month m
         JOIN projects_region r ON r.code = m.region_code AND r.active
         WHERE m.deal_month >= $1 GROUP BY 1 ORDER BY 1 DESC",
    )
    .bind(month_start(today, 12))
    .fetch_all(&app.db)
    .await?;
    let rent_monthly: Vec<(NaiveDate, i64, i64)> = sqlx::query_as(
        "SELECT m.deal_month, sum(m.jeonse)::int8, sum(m.wolse)::int8 FROM projects_aptrent_month m
         JOIN projects_region r ON r.code = m.region_code AND r.active
         WHERE m.deal_month >= $1 GROUP BY 1",
    )
    .bind(month_start(today, 12))
    .fetch_all(&app.db)
    .await?;
    let national_ratio: Option<(f64, i64)> = sqlx::query_as(
        "SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY jeonse_ratio)::float8, count(*) FROM projects_region
         WHERE active AND jeonse_ratio IS NOT NULL HAVING count(*) > 0",
    )
    .fetch_optional(&app.db)
    .await?;
    let weekly = crate::handlers::priceindex::overview(&app.db, 5).await?;
    let region_count = rows.len() as i64;
    #[allow(clippy::type_complexity)]
    let top: Vec<(String, String, String, NaiveDate, String, String, Decimal, Option<i16>, i32, Option<i32>)> = sqlx::query_as(
        "SELECT t.region_code, r.sido, r.name, t.deal_date, t.apt_name, t.dong, t.area, t.floor, t.price, c.id
         FROM (SELECT * FROM projects_apttrade WHERE deal_date >= $1 AND NOT cancelled ORDER BY price DESC, deal_date DESC LIMIT 10) t
         JOIN projects_region r ON r.code = t.region_code
         LEFT JOIN LATERAL (SELECT id FROM projects_aptcomplex c WHERE c.region_code = t.region_code AND c.dong = t.dong
                            AND c.apt_name = t.apt_name AND c.summary IS NOT NULL ORDER BY c.trades_12m DESC LIMIT 1) c ON true
         ORDER BY t.price DESC, t.deal_date DESC",
    )
    .bind(today - Duration::days(30))
    .fetch_all(&app.db)
    .await?;
    // The busiest complexes nationwide (the indexed set), linked from here.
    #[allow(clippy::type_complexity)]
    let busy: Vec<(i32, String, String, String, String, String, i32, i32, Option<i32>, Option<Decimal>)> = sqlx::query_as(
        "SELECT c.id, c.region_code, r.sido, r.name, c.dong, c.apt_name, c.trades_3m, c.trades_12m, c.median_pyeong, c.jeonse_ratio
         FROM projects_aptcomplex c JOIN projects_region r ON r.code = c.region_code AND r.active
         WHERE c.indexed ORDER BY c.trades_3m DESC, c.trades_12m DESC, c.id LIMIT 20",
    )
    .fetch_all(&app.db)
    .await?;
    let synced: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_apttrade_month HAVING max(fetched_at) IS NOT NULL")
            .fetch_optional(&app.db)
            .await?;
    Ok(json!({
            "groups": groups.into_iter().map(|(g, rows)| json!({"name": g, "short": short_sido(&g), "rows": rows})).collect::<Vec<_>>(),
            "last_month": month_label(last_month),
            "this_month": month_label(this_month),
            "monthly": monthly.iter().map(|(m, n, regions)| {
                let rent = rent_monthly.iter().find(|r| r.0 == *m);
                json!({
                    "month": month_label(*m), "trades": fmt_num(*n as f64, 0), "partial": *regions < region_count || *m == this_month,
                    "jeonse": rent.map(|r| fmt_num(r.1 as f64, 0)), "wolse": rent.map(|r| fmt_num(r.2 as f64, 0)),
                })
            }).collect::<Vec<_>>(),
            "has_rent": !rent_monthly.is_empty(),
            "national_ratio": national_ratio.map(|(r, n)| json!({"ratio": fmt_num(r, 1), "districts": n})),
            "weekly": weekly,
            "busy": busy.iter().map(|(id, code, sido, name, dong, apt, n3, n12, per_pyeong, ratio)| json!({
                "url": crate::handlers::aptcomplex::url(code, *id), "apt": apt, "dong": dong,
                "region": format!("{} {}", short_sido(sido), name),
                "region_url": crate::routes::reverse("apt_trade_region", std::slice::from_ref(code)).unwrap_or_default(),
                "n3": n3, "n12": n12, "per_pyeong": per_pyeong.map(|v| fmt_num(v as f64, 0)),
                "ratio": ratio.as_ref().map(|r| fmt_num(num(r), 1)),
            })).collect::<Vec<_>>(),
            "top": top.iter().map(|(code, sido, name, date, apt, dong, area, floor, price, complex)| json!({
                "url": crate::routes::reverse("apt_trade_region", std::slice::from_ref(code)).unwrap_or_default(),
                "complex_url": complex.map(|id| crate::handlers::aptcomplex::url(code, id)),
                "region": format!("{} {}", short_sido(sido), name), "date": date.to_string(), "apt": apt, "dong": dong,
                "area": fmt_num(num(area), 2), "pyeong": pyeong(num(area)), "floor": floor, "price": eok(*price as i64),
            })).collect::<Vec<_>>(),
            "synced_at": synced.map(|(t,)| kst(&t)),
            "has_data": synced.is_some(),
            "has_key": !app.config.data_go_kr_api_key.is_empty(),
    }))
}

pub async fn trades_region(app: &Shared, req: Req) -> HandlerResult {
    let code = req.route.param("code").to_string();
    if code.len() != 5 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::NotFound);
    }
    let today = today_kst();
    #[allow(clippy::type_complexity)]
    let region: Option<(String, String, bool, Option<Decimal>, Option<i32>)> =
        sqlx::query_as("SELECT sido, name, active, jeonse_ratio, jeonse_ratio_pairs FROM projects_region WHERE code = $1")
            .bind(&code)
            .fetch_optional(&app.db)
            .await?;
    // A retired code (행정구역 change): its history lives under the new code.
    let moved_to = successors(&code);
    if let [only] = moved_to
        && !region.as_ref().is_some_and(|r| r.2)
    {
        let url = crate::routes::reverse("apt_trade_region", &[only.to_string()]).unwrap_or_default();
        return Ok(crate::app::redirect(&url, true));
    }
    let (sido, name, active, ratio, ratio_pairs) = region.ok_or(AppError::NotFound)?;
    let successor_rows: Vec<(String, String, String)> = if active || moved_to.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as("SELECT code, sido, name FROM projects_region WHERE code = ANY($1) ORDER BY code")
            .bind(moved_to.iter().map(|c| c.to_string()).collect::<Vec<_>>())
            .fetch_all(&app.db)
            .await?
    };
    let months: Vec<(NaiveDate, i32, Option<i32>, Option<i32>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT deal_month, trades, median_price, median_pyeong_price, fetched_at FROM projects_apttrade_month
         WHERE region_code = $1 ORDER BY deal_month DESC LIMIT 24",
    )
    .bind(&code)
    .fetch_all(&app.db)
    .await?;
    let recent: Vec<TradeRow> = sqlx::query_as(
        "SELECT deal_date, apt_name, dong, area, floor, price, build_year, cancelled, direct FROM projects_apttrade
         WHERE region_code = $1 AND deal_date >= $2 ORDER BY deal_date DESC, id DESC LIMIT 100",
    )
    .bind(&code)
    .bind(month_start(today, crate::jobs::apt_trade::MONTHS - 1))
    .fetch_all(&app.db)
    .await?;
    let since = today - Duration::days(92);
    let top_price: Vec<TradeRow> = sqlx::query_as(
        "SELECT deal_date, apt_name, dong, area, floor, price, build_year, cancelled, direct FROM projects_apttrade
         WHERE region_code = $1 AND deal_date >= $2 AND NOT cancelled ORDER BY price DESC, deal_date DESC LIMIT 10",
    )
    .bind(&code)
    .bind(since)
    .fetch_all(&app.db)
    .await?;
    let complexes: Vec<(String, String, i64, f64, i32, NaiveDate)> = sqlx::query_as(
        "SELECT apt_name, dong, count(*), percentile_cont(0.5) WITHIN GROUP (ORDER BY price), max(price), max(deal_date)
         FROM projects_apttrade WHERE region_code = $1 AND deal_date >= $2 AND NOT cancelled
         GROUP BY apt_name, dong ORDER BY count(*) DESC, max(price) DESC LIMIT 15",
    )
    .bind(&code)
    .bind(since)
    .fetch_all(&app.db)
    .await?;
    // The months before only feed the 단지 pages.
    let rents_from = month_start(today, crate::jobs::apt_rent::MONTHS - 1);
    let rent_months: Vec<RentMonth> = sqlx::query_as(
        "SELECT deal_month, contracts, jeonse, median_jeonse, median_jeonse_pyeong, wolse, median_wolse_deposit, median_monthly_rent,
                renewals, rr_used, fetched_at
         FROM projects_aptrent_month WHERE region_code = $1 AND deal_month >= $2 ORDER BY deal_month DESC",
    )
    .bind(&code)
    .bind(rents_from)
    .fetch_all(&app.db)
    .await?;
    let recent_rents: Vec<RentRow> = sqlx::query_as(
        "SELECT deal_date, apt_name, dong, area, floor, deposit, monthly_rent, renewal, rr_used, pre_deposit, pre_monthly_rent
         FROM projects_aptrent WHERE region_code = $1 AND deal_date >= $2 ORDER BY deal_date DESC, id DESC LIMIT 50",
    )
    .bind(&code)
    .bind(rents_from)
    .fetch_all(&app.db)
    .await?;
    let ratio_sql = format!("{} ORDER BY s.n + j.n DESC, ratio DESC LIMIT 20", crate::jobs::apt_rent::COMPLEX_RATIO_SQL);
    #[allow(clippy::type_complexity)]
    let complex_ratios: Vec<(String, String, String, Decimal, f64, i64, f64, i64, f64)> = sqlx::query_as(sqlx::AssertSqlSafe(ratio_sql))
        .bind(month_start(today, crate::jobs::apt_rent::RATIO_MONTHS))
        .bind(Some(code.clone()))
        .fetch_all(&app.db)
        .await?;
    let has_data = months.iter().any(|m| m.1 > 0) || rent_months.iter().any(|m| m.contracts > 0);
    let latest_full = months.iter().find(|m| m.0 < month_start(today, 0) && m.1 > 0);
    // 전월세 for the same month as the 매매 summary, else the latest full month.
    let rent_latest = latest_full
        .and_then(|t| rent_months.iter().find(|r| r.deal_month == t.0 && r.contracts > 0))
        .or_else(|| rent_months.iter().find(|r| r.deal_month < month_start(today, 0) && r.contracts > 0));
    let short = short_sido(&sido);
    let weekly = crate::handlers::priceindex::for_region(&app.db, &code, &index_sido(&sido, &name), req.get("year")).await?;
    let sido_patterns: Vec<String> =
        std::iter::once(sido.as_str()).chain(sido_aliases(&sido).iter().copied()).map(|s| format!("{s}%")).collect();
    let open_subs: Vec<(String, String, Option<NaiveDate>, String)> = sqlx::query_as(
        "SELECT pblanc_no, house_name, coalesce(special_start, receipt_start), address FROM projects_aptsubscription
         WHERE coalesce(receipt_end, receipt_start, special_end) >= $1 AND address LIKE ANY($2)
         ORDER BY coalesce(special_start, receipt_start) LIMIT 10",
    )
    .bind(today)
    .bind(&sido_patterns)
    .fetch_all(&app.db)
    .await?;
    let all_regions = regions(app).await?;
    // Complex pages (`sync_apt_complexes`): names in the tables link to them.
    let complex_rows: Vec<(i32, String, String, i32, i32)> = sqlx::query_as(
        "SELECT id, dong, apt_name, trades_12m, rents_12m FROM projects_aptcomplex
         WHERE region_code = $1 AND summary IS NOT NULL ORDER BY dong, trades_12m + rents_12m DESC, apt_name, id",
    )
    .bind(&code)
    .fetch_all(&app.db)
    .await?;
    let mut links: std::collections::HashMap<(&str, &str), String> = std::collections::HashMap::new();
    let mut by_dong: Vec<(String, Vec<Value>)> = Vec::new();
    for (id, dong, apt, trades, rents) in &complex_rows {
        let url = crate::handlers::aptcomplex::url(&code, *id);
        links.entry((dong.as_str(), apt.as_str())).or_insert_with(|| url.clone());
        let item = json!({"url": url, "name": apt, "trades": trades, "rents": rents});
        match by_dong.last_mut() {
            Some((d, list)) if d == dong => list.push(item),
            _ => by_dong.push((dong.clone(), vec![item])),
        }
    }
    let link = |mut v: Value| -> Value {
        let url = links.get(&(v["dong"].as_str().unwrap_or(""), v["apt"].as_str().unwrap_or(""))).cloned();
        v["url"] = json!(url);
        v
    };
    let subs: Vec<Value> = open_subs
        .iter()
        .filter(|(_, _, _, address)| region_of(address, &all_regions).is_some_and(|r| r.0 == code))
        .map(|(id, house, start, _)| {
            json!({"url": crate::routes::reverse("apt_subscription_detail", std::slice::from_ref(id)).unwrap_or_default(), "name": house, "start": day(*start)})
        })
        .collect();
    let neighbors: Vec<Value> = all_regions
        .iter()
        .filter(|r| r.1 == sido && r.0 != code)
        .map(|r| json!({"url": crate::routes::reverse("apt_trade_region", std::slice::from_ref(&r.0)).unwrap_or_default(), "name": r.2}))
        .collect();
    render(
        app,
        &req,
        "apt-trade-region.html",
        json!({
            "code": code,
            "sido": sido,
            "short_sido": short,
            "name": name,
            "active": active,
            "successors": successor_rows.iter().map(|(c, s, n)| json!({
                "url": crate::routes::reverse("apt_trade_region", std::slice::from_ref(c)).unwrap_or_default(),
                "name": format!("{} {}", short_sido(s), n),
            })).collect::<Vec<_>>(),
            "has_data": has_data,
            "latest": latest_full.map(|m| json!({
                "month": month_label(m.0), "trades": fmt_num(m.1 as f64, 0),
                "median": m.2.map(|v| won_text(v as i64)), "per_pyeong": m.3.map(|v| fmt_num(v as f64, 0)),
            })),
            "months": months.iter().map(|(m, n, median, per_pyeong, _)| {
                let rent = rent_months.iter().find(|r| r.deal_month == *m);
                json!({
                    "month": month_label(*m), "trades": fmt_num(*n as f64, 0),
                    "median": median.map(|v| eok(v as i64)), "per_pyeong": per_pyeong.map(|v| fmt_num(v as f64, 0)),
                    "partial": *m == month_start(today, 0),
                    "jeonse": rent.map(|r| fmt_num(r.jeonse as f64, 0)),
                    "median_jeonse": rent.and_then(|r| r.median_jeonse).map(|v| eok(v as i64)),
                    "wolse": rent.map(|r| fmt_num(r.wolse as f64, 0)),
                })
            }).collect::<Vec<_>>(),
            "rent_latest": rent_latest.map(rent_summary),
            "recent_rents": recent_rents.iter().map(rent_view).map(link).collect::<Vec<_>>(),
            "has_rent": !rent_months.is_empty(),
            "jeonse_ratio": ratio.as_ref().map(|r| json!({"ratio": fmt_num(num(r), 1), "pairs": ratio_pairs, "months": crate::jobs::apt_rent::RATIO_MONTHS})),
            "complex_ratios": complex_ratios.iter().map(|(_, apt, dong, area, price, n, deposit, jn, ratio)| json!({
                "apt": apt, "dong": dong, "area": fmt_num(num(area), 2), "pyeong": pyeong(num(area)),
                "price": eok(price.round() as i64), "trades": n, "jeonse": eok(deposit.round() as i64), "rents": jn,
                "ratio": fmt_num(*ratio, 1), "high": *ratio >= 80.0,
            })).map(link).collect::<Vec<_>>(),
            "weekly": weekly,
            "recent": recent.iter().map(trade_view).map(link).collect::<Vec<_>>(),
            "top_price": top_price.iter().map(trade_view).map(link).collect::<Vec<_>>(),
            "complexes": complexes.iter().map(|(apt, dong, n, median, max, last)| json!({
                "apt": apt, "dong": dong, "count": n, "median": eok(median.round() as i64), "max": eok(*max as i64), "last": last.to_string(),
            })).map(link).collect::<Vec<_>>(),
            "complex_dongs": by_dong.iter().map(|(d, list)| json!({"dong": d, "complexes": list})).collect::<Vec<_>>(),
            "complex_count": complex_rows.len(),
            "subscriptions": subs,
            "neighbors": neighbors,
            "synced_at": months.iter().map(|m| m.4).chain(rent_months.iter().map(|m| m.fetched_at)).max().as_ref().map(kst),
            "has_key": !app.config.data_go_kr_api_key.is_empty(),
        }),
    )
    .await
}

#[derive(sqlx::FromRow)]
struct RentMonth {
    deal_month: NaiveDate,
    contracts: i32,
    jeonse: i32,
    median_jeonse: Option<i32>,
    median_jeonse_pyeong: Option<i32>,
    wolse: i32,
    median_wolse_deposit: Option<i32>,
    median_monthly_rent: Option<i32>,
    renewals: i32,
    rr_used: i32,
    fetched_at: DateTime<Utc>,
}

/// Share as a whole percent text, or None for an empty base.
fn share(part: i32, whole: i32) -> Option<String> {
    (whole > 0).then(|| format!("{}%", fmt_num(part as f64 / whole as f64 * 100.0, 0)))
}

fn rent_summary(m: &RentMonth) -> Value {
    json!({
        "month": month_label(m.deal_month),
        "contracts": fmt_num(m.contracts as f64, 0),
        "jeonse": fmt_num(m.jeonse as f64, 0),
        "median_jeonse": m.median_jeonse.map(|v| won_text(v as i64)),
        "median_jeonse_short": m.median_jeonse.map(|v| eok(v as i64)),
        "jeonse_pyeong": m.median_jeonse_pyeong.map(|v| fmt_num(v as f64, 0)),
        "wolse": fmt_num(m.wolse as f64, 0),
        "wolse_share": share(m.wolse, m.contracts),
        "wolse_deposit": m.median_wolse_deposit.map(|v| eok(v as i64)),
        "monthly_rent": m.median_monthly_rent.map(|v| fmt_num(v as f64, 0)),
        "renewal_share": share(m.renewals, m.contracts),
        "rr_share": share(m.rr_used, m.renewals),
    })
}

type RentRow = (NaiveDate, String, String, Decimal, Option<i16>, i32, i32, bool, bool, Option<i32>, Option<i32>);

/// "3억 5,000" for 전세, "1억/120" (보증금/월세) for 월세.
pub fn rent_text(deposit: i32, monthly: i32) -> String {
    if monthly == 0 { eok(deposit as i64) } else { format!("{}/{}", eok(deposit as i64), fmt_num(monthly as f64, 0)) }
}

fn rent_view(r: &RentRow) -> Value {
    let (date, apt, dong, area, floor, deposit, monthly, renewal, rr_used, pre_deposit, pre_monthly) = r;
    json!({
        "date": date.to_string(), "apt": apt, "dong": dong,
        "area": fmt_num(num(area), 2), "pyeong": pyeong(num(area)), "floor": floor,
        "kind": if *monthly == 0 { "전세" } else { "월세" },
        "price": rent_text(*deposit, *monthly),
        "renewal": renewal, "rr_used": rr_used,
        "previous": pre_deposit.map(|d| rent_text(d, pre_monthly.unwrap_or(0))),
    })
}

/// 청약홈 sends numbers as bare digits: 15550074 -> 1555-0074, 0326110105 -> 032-611-0105.
/// Anything else (already dashed, two numbers in one field) is shown as it came.
fn phone_text(raw: &str) -> String {
    let raw = raw.trim();
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return raw.to_string();
    }
    let area = if raw.starts_with("02") { 2 } else { 3 };
    match raw.len() {
        8 if raw.starts_with('1') => format!("{}-{}", &raw[..4], &raw[4..]),
        9..=11 if raw.starts_with('0') && raw.len() - area >= 7 => {
            let last = raw.len() - 4;
            format!("{}-{}-{}", &raw[..area], &raw[area..last], &raw[last..])
        }
        _ => raw.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_numbers() {
        assert_eq!(phone_text("15550074"), "1555-0074");
        assert_eq!(phone_text("0326110105"), "032-611-0105");
        assert_eq!(phone_text("025551234"), "02-555-1234");
        assert_eq!(phone_text("0212345678"), "02-1234-5678");
        assert_eq!(phone_text("01012345678"), "010-1234-5678");
        assert_eq!(phone_text("02-555-1234"), "02-555-1234");
        assert_eq!(phone_text("032611"), "032611");
        assert_eq!(phone_text(""), "");
    }

    #[test]
    fn area_slugs() {
        assert_eq!(area_by_slug("seoul"), Some(&("seoul", "서울")));
        assert_eq!(area_by_slug("2026000101"), None);
        assert_eq!(AREAS.len(), 17);
        // Area slugs never look like 청약 notice numbers.
        assert!(AREAS.iter().all(|(s, _)| !s.chars().any(|c| c.is_ascii_digit())));
    }

    #[test]
    fn formats_rents() {
        assert_eq!(rent_text(35000, 0), "3억 5,000");
        assert_eq!(rent_text(10000, 120), "1억/120");
        assert_eq!(rent_text(500, 60), "500/60");
        assert_eq!(share(1, 3).as_deref(), Some("33%"));
        assert_eq!(share(1, 0), None);
    }

    #[test]
    fn formats_prices_and_months() {
        assert_eq!(eok(125000), "12억 5,000");
        assert_eq!(eok(9000), "9,000");
        assert_eq!(eok(130000), "13억");
        assert_eq!(won_text(130000), "13억원");
        assert_eq!(won_text(125000), "12억 5,000만원");
        assert_eq!(won_text(9000), "9,000만원");
        assert_eq!(year_month("202903"), "2029년 3월");
        assert_eq!(year_month(""), "");
        assert_eq!(short_sido("서울특별시"), "서울");
        assert_eq!(short_sido("전북특별자치도"), "전북");
        assert_eq!(short_sido("충청남도"), "충남");
        assert_eq!(short_sido("광주광역시"), "광주");
        assert_eq!(short_sido("경기도"), "경기");
        assert_eq!(short_sido("전남광주통합특별시"), "전남광주");
        assert_eq!(index_sido("전남광주통합특별시", "광산구"), "광주");
        assert_eq!(index_sido("전남광주통합특별시", "담양군"), "전남");
        assert_eq!(index_sido("경기도", "화성시 동탄구"), "경기");
    }

    #[test]
    fn subscription_status_and_summary() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
        let today = d("2026-12-10").unwrap();
        assert_eq!(sub_status(d("2026-12-14"), d("2026-12-16"), d("2026-12-23"), today), ("upcoming", "접수 예정", Some(4)));
        assert_eq!(sub_status(d("2026-12-08"), d("2026-12-10"), d("2026-12-17"), today).0, "open");
        assert_eq!(sub_status(d("2026-12-01"), d("2026-12-03"), d("2026-12-10"), today).0, "waiting");
        assert_eq!(sub_status(d("2026-12-01"), d("2026-12-03"), d("2026-12-09"), today).0, "closed");
        let models = json!([{"general": 40}, {"general": 10}]);
        let comp = json!([{"rank": "1", "applications": 500}, {"rank": "1", "applications": 100}, {"rank": "2", "applications": 50}]);
        let scores = json!([{"low": "62"}, {"low": "0"}, {"low": "-"}, {"low": "55"}]);
        assert_eq!(summary(&models, &comp, &scores), (Some(12.0), Some(55.0)));
        assert_eq!(summary(&Value::Null, &Value::Null, &Value::Null), (None, None));
    }

    #[test]
    fn finds_the_region_of_an_address() {
        let r = |c: &str, s: &str, n: &str| (c.to_string(), s.to_string(), n.to_string());
        let regions = vec![
            r("11140", "서울특별시", "중구"),
            r("11680", "서울특별시", "강남구"),
            r("41111", "경기도", "수원시 장안구"),
            r("41590", "경기도", "화성시"),
            r("36110", "세종특별자치시", "세종시"),
        ];
        assert_eq!(region_of("서울특별시 강남구 개포동 1", &regions).unwrap().0, "11680");
        assert_eq!(region_of("경기도 수원시 장안구 정자동", &regions).unwrap().0, "41111");
        assert_eq!(region_of("세종특별자치시 산울동 1", &regions).unwrap().0, "36110");
        assert!(region_of("경기도 성남시 분당구", &regions).is_none());
        assert!(region_of("부산광역시 중구", &regions).is_none());
        // 전남광주통합특별시 districts, also under the former 시도 names.
        let merged =
            vec![r("12150", "전남광주통합특별시", "순천시"), r("12210", "전남광주통합특별시", "동구"), r("26170", "부산광역시", "동구")];
        assert_eq!(region_of("전남광주통합특별시 순천시 조례동 1", &merged).unwrap().0, "12150");
        assert_eq!(region_of("전라남도 순천시 해룡면 신대리", &merged).unwrap().0, "12150");
        assert_eq!(region_of("광주광역시 동구 학동 1", &merged).unwrap().0, "12210");
        assert_eq!(region_of("부산광역시 동구 초량동", &merged).unwrap().0, "26170");
    }

    #[test]
    fn region_successors_are_well_formed() {
        let five = |c: &str| c.len() == 5 && c.chars().all(|ch| ch.is_ascii_digit());
        for (old, new) in REGION_SUCCESSORS {
            assert!(five(old) && !new.is_empty() && new.iter().all(|c| five(c) && c != old), "{old}");
            // A successor is a current code, never itself retired.
            assert!(new.iter().all(|c| successors(c).is_empty()), "{old}");
        }
        let mut olds: Vec<&str> = REGION_SUCCESSORS.iter().map(|(o, _)| *o).collect();
        olds.sort();
        olds.dedup();
        assert_eq!(olds.len(), REGION_SUCCESSORS.len(), "duplicate old code");
        assert_eq!(successors("46150"), ["12150"]);
        assert_eq!(successors("28260"), ["28275", "28290"]);
        assert!(successors("11680").is_empty());
    }
}
