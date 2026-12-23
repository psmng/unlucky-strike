//! /projects/my-apt/ (내 관심 아파트): the 매매 our collection first saw
//! today, this week's record prices, and the visitor's saved complexes.
//!
//! What a visitor saved stays in the browser (`static/projects/js/my-apt.js`,
//! localStorage). The server only answers "what is new for these ids": the
//! lookup is a POST so the ids are not in the URL, which nginx logs, and it
//! neither stores nor logs them.

use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Value, json};

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::fx::fmt_num;
use crate::handlers::aptcomplex::{change, url};
use crate::handlers::realestate::{eok, short_sido, won_text};
use crate::jobs::apt_complex::{AreaStat, SALE_MONTHS, Summary, TradePt, area_key};
use crate::jobs::apt_news::NEWS_DAYS;
use crate::jobs::apt_trade::month_start;
use crate::util::today_kst;

/// Region tabs: 시도 code and name; other codes go under 그 외 지역.
const REGIONS: &[(&str, &str)] = &[("11", "서울"), ("41", "경기"), ("28", "인천"), ("26", "부산")];
/// New deals listed per tab, and how many of them show at first.
const ROWS: usize = 30;
const ROWS_OPEN: usize = 10;
const RECORDS: i64 = 20;
/// Complexes one browser can save (`MAX` in my-apt.js).
const SAVED_MAX: usize = 30;
const HITS: i64 = 8;
/// New deals sent per saved complex; the page shows the first few.
const SAVED_NEWS: usize = 20;

/// "12월 23일(수)"
fn day_text(d: NaiveDate) -> String {
    let weekday = ["월", "화", "수", "목", "금", "토", "일"][d.weekday().num_days_from_monday() as usize];
    format!("{}월 {}일({weekday})", d.month(), d.day())
}

fn short_day(d: NaiveDate) -> String {
    d.format("%m.%d").to_string()
}

/// "84㎡ 5층"
fn size(area: f64, floor: Option<i16>) -> String {
    match floor {
        Some(f) => format!("{}㎡ {f}층", area_key(area)),
        None => format!("{}㎡", area_key(area)),
    }
}

/// Price difference against the deal before: "+1억 2,000", "-500", "같음".
fn difference(price: i32, before: i32) -> Value {
    let (text, dir) = match price - before {
        0 => ("같음".to_string(), "flat"),
        d if d > 0 => (format!("+{}", eok(d as i64)), "up"),
        d => (format!("-{}", eok(-d as i64)), "down"),
    };
    json!({"text": text, "dir": dir})
}

/// Tabs a 시군구 code belongs to: 0 is 전국, the last one 그 외 지역.
fn tab_of(code: &str) -> usize {
    REGIONS.iter().position(|(prefix, _)| code.starts_with(prefix)).unwrap_or(REGIONS.len()) + 1
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i32,
    region_code: String,
    sido: String,
    region: String,
    apt_name: String,
    deal_date: NaiveDate,
    area: f64,
    floor: Option<i16>,
    price: i32,
    prev_price: Option<i32>,
    top_price: Option<i32>,
    top_date: Option<NaiveDate>,
    top_from: Option<NaiveDate>,
}

const ROW_SQL: &str =
    "SELECT c.id, c.region_code, r.sido, r.name AS region, c.apt_name, n.deal_date, n.area::float8 AS area, n.floor, n.price,
        n.prev_price, n.top_price, n.top_date, n.top_from
     FROM projects_aptnews n JOIN projects_aptcomplex c ON c.id = n.complex_id AND c.summary IS NOT NULL
     JOIN projects_region r ON r.code = c.region_code AND r.active";

impl Row {
    fn view(&self) -> Value {
        json!({
            "id": self.id,
            "url": url(&self.region_code, self.id),
            "name": self.apt_name,
            "region": format!("{} {}", short_sido(&self.sido), self.region),
            "size": size(self.area, self.floor),
            "price": eok(self.price as i64),
            "date": short_day(self.deal_date),
            "diff": self.prev_price.map(|p| difference(self.price, p)),
        })
    }
}

/// The newest deals of each tab as one list: a row names the tabs it is in,
/// and the page shows the tab chosen. `rows` come newest first.
fn tabbed(rows: &[Row]) -> (Vec<Value>, Vec<Value>) {
    let mut counts = vec![0usize; REGIONS.len() + 2];
    let mut list = Vec::new();
    for row in rows {
        let mut tabs = Vec::new();
        for tab in [0, tab_of(&row.region_code)] {
            if counts[tab] < ROWS {
                tabs.push(tab.to_string());
            }
            counts[tab] += 1;
        }
        if tabs.is_empty() {
            continue;
        }
        let mut view = row.view();
        view["tabs"] = json!(tabs.join(" "));
        view["open"] = json!(tabs[0] == "0" && counts[0] <= ROWS_OPEN);
        list.push(view);
    }
    let names = std::iter::once("전국").chain(REGIONS.iter().map(|r| r.1)).chain(["그 외 지역"]);
    let tabs = names
        .zip(&counts)
        .enumerate()
        .map(|(i, (name, n))| json!({"key": i, "name": name, "count": n, "text": fmt_num(*n as f64, 0)}))
        .collect();
    (tabs, list)
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    // The news changes once a day; built every 5 minutes at most.
    static PAGE: crate::util::TtlCache<NaiveDate, Value> = crate::util::TtlCache::new(std::time::Duration::from_secs(300));
    let today = today_kst();
    let page = PAGE.get_or_load(today, || page_data(app, today)).await?;
    render(app, &req, "my-apt.html", &*page).await
}

async fn page_data(app: &Shared, today: NaiveDate) -> anyhow::Result<Value> {
    let (asof,): (Option<NaiveDate>,) = sqlx::query_as("SELECT max(first_seen) FROM projects_aptnews").fetch_one(&app.db).await?;
    let (mut fresh, mut records): (Vec<Row>, Vec<Row>) = Default::default();
    if let Some(asof) = asof {
        fresh = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{ROW_SQL} WHERE n.first_seen = $1 ORDER BY n.deal_date DESC, c.trades_12m DESC, n.price DESC, n.id"
        )))
        .bind(asof)
        .fetch_all(&app.db)
        .await?;
        records = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{ROW_SQL} WHERE n.first_seen > $1 AND n.top_price > 0
             ORDER BY n.price::float8 / n.top_price DESC, n.price DESC, n.id LIMIT $2"
        )))
        .bind(asof - Duration::days(NEWS_DAYS))
        .bind(RECORDS)
        .fetch_all(&app.db)
        .await?;
    }
    let popular: Vec<(i32, String)> =
        sqlx::query_as("SELECT id, apt_name FROM projects_aptcomplex WHERE indexed ORDER BY trades_3m DESC, trades_12m DESC, id LIMIT 4")
            .fetch_all(&app.db)
            .await?;
    let (tabs, rows) = tabbed(&fresh);
    Ok(json!({
        "asof": asof.map(|d| d.to_string()),
        "asof_text": asof.map(day_text),
        "is_today": asof == Some(today),
        "tabs": tabs,
        "rows": rows,
        "total": fresh.len(),
        // Each 시군구 is stored back to its own month: the latest holds for all.
        "record_from": records.iter().filter_map(|r| r.top_from).max().map(|d| format!("{}년 {}월", d.year(), d.month())),
        "records": records.iter().map(|r| {
            let mut view = r.view();
            view["old"] = json!(r.top_price.map(|p| eok(p as i64)));
            view["old_date"] = json!(r.top_date.map(|d| d.format("%y.%m").to_string()));
            view["raise"] = json!(r.top_price.and_then(|p| change(p, r.price)));
            view
        }).collect::<Vec<_>>(),
        "popular": popular.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>(),
        "max": SAVED_MAX,
    }))
}

/// POST /projects/api/my-apt/: `ids` (saved complexes) or `q` (a name to
/// find), answered with a piece of HTML for the page to put in.
pub async fn lookup(app: &Shared, req: Req) -> HandlerResult {
    if !req.is_post() {
        return Err(AppError::NotFound);
    }
    let form = req.lookup_form().await?;
    let field = |name: &str| form.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    let mut response = if let Some(ids) = field("ids") {
        let mut ids: Vec<i32> = ids.split(',').filter_map(|v| v.trim().parse().ok()).collect();
        ids.truncate(SAVED_MAX);
        render(app, &req, "_my_apt_saved.html", json!({"saved": saved(app, &ids).await?})).await?
    } else if let Some(q) = field("q") {
        let words = search_words(q);
        if words.is_empty() {
            return Err(AppError::BadRequest("q is empty".into()));
        }
        render(app, &req, "_my_apt_hits.html", json!({"hits": search(app, &words).await?})).await?
    } else {
        return Err(AppError::BadRequest("ids or q is required".into()));
    };
    response.headers_mut().insert("cache-control", axum::http::HeaderValue::from_static("no-store"));
    Ok(response)
}

/// The words of a search as LIKE patterns: "수원 자이아파트" -> 수원, 자이.
fn search_words(q: &str) -> Vec<String> {
    let q: String = q.chars().take(60).collect();
    let words: Vec<&str> = q.split_whitespace().map(|w| w.strip_suffix("아파트").unwrap_or(w)).filter(|w| !w.is_empty()).take(5).collect();
    if words.iter().map(|w| w.chars().count()).sum::<usize>() < 2 {
        return Vec::new();
    }
    words.into_iter().map(crate::util::like_contains).collect()
}

/// Complexes whose name and place hold every word, busiest first.
async fn search(app: &Shared, words: &[String]) -> anyhow::Result<Vec<Value>> {
    let rows: Vec<(i32, String, String, String, String)> = sqlx::query_as(
        "SELECT c.id, r.sido, r.name, c.dong, c.apt_name
         FROM projects_aptcomplex c JOIN projects_region r ON r.code = c.region_code AND r.active
         WHERE c.summary IS NOT NULL AND replace(c.apt_name, ' ', '') || ' ' || r.sido || ' ' || r.name || ' ' || c.dong ILIKE ALL($1)
         ORDER BY c.trades_12m + c.rents_12m DESC, c.id LIMIT $2",
    )
    .bind(words)
    .bind(HITS)
    .fetch_all(&app.db)
    .await?;
    Ok(rows
        .iter()
        .map(|(id, sido, region, dong, name)| json!({"id": id, "name": name, "place": format!("{} {region} {dong}", short_sido(sido))}))
        .collect())
}

/// The saved complexes in the order asked for.
async fn saved(app: &Shared, ids: &[i32]) -> anyhow::Result<Vec<Value>> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(i32, String, String, String, Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT c.id, c.region_code, c.apt_name, c.dong, r.sido, r.name, c.summary::text
         FROM projects_aptcomplex c LEFT JOIN projects_region r ON r.code = c.region_code
         WHERE c.id = ANY($1) ORDER BY array_position($1, c.id)",
    )
    .bind(ids)
    .fetch_all(&app.db)
    .await?;
    let today = today_kst();
    Ok(rows
        .iter()
        .map(|(id, code, name, dong, sido, region, summary)| {
            let summary: Option<Summary> = summary.as_deref().and_then(|s| serde_json::from_str(s).ok());
            json!({
                "id": id,
                "url": url(code, *id),
                "name": name,
                "place": format!("{} {} {dong}", short_sido(sido.as_deref().unwrap_or("")), region.as_deref().unwrap_or("")).trim(),
                "main": summary.as_ref().and_then(|s| s.main),
                "areas": summary.as_ref().map(|s| s.areas.iter().map(|a| area_view(name, a, today)).collect::<Vec<_>>()).unwrap_or_default(),
                "news": summary.as_ref().map(|s| new_deals(&s.trades)).unwrap_or_default(),
            })
        })
        .collect())
}

/// The latest price of an area against its record, 전세가율 now and six months
/// ago, and the two-year line.
fn area_view(name: &str, a: &AreaStat, today: NaiveDate) -> Value {
    let last = a.brokered.as_ref().or(a.last.as_ref());
    let gap = match (&a.top, last) {
        (Some(top), Some(last)) if last.p >= top.p => Some(json!({"text": "최고가", "dir": "up"})),
        (Some(top), Some(last)) => change(top.p, last.p).map(|c| json!({"text": c["pct"], "dir": c["dir"]})),
        _ => None,
    };
    json!({
        "key": a.key,
        "last": last.map(|d| json!({"price": eok(d.p as i64), "date": d.d.format("%y.%m.%d").to_string(), "floor": d.f})),
        "gap": gap,
        "top": a.top.as_ref().map(|t| json!({"price": eok(t.p as i64), "date": t.d.format("%y.%m").to_string()})),
        "ratio": a.ratio.map(|r| format!("{r:.1}%")),
        "ratio_prev": a.ratio_prev.map(|r| format!("{r:.1}%")),
        "chart": spark(name, a, today),
    })
}

/// Monthly median 매매 of the last two years in a 160 x 48 box, the record as
/// the line on top (y = 4).
fn spark(name: &str, a: &AreaStat, today: NaiveDate) -> Option<Value> {
    let start = month_start(today, SALE_MONTHS - 1);
    let index = |m: NaiveDate| (m.year() - start.year()) * 12 + m.month0() as i32 - start.month0() as i32;
    let points: Vec<(i32, i32)> =
        a.months.iter().filter_map(|m| Some((index(m.m), m.sp?))).filter(|(i, _)| (0..SALE_MONTHS as i32).contains(i)).collect();
    let lo = points.iter().map(|p| p.1).min()?;
    let hi = points.iter().map(|p| p.1).chain(a.top.as_ref().map(|t| t.p)).max()?;
    let place = |(i, p): (i32, i32)| {
        let x = f64::from(i) * 160.0 / f64::from(SALE_MONTHS - 1);
        let y = if hi > lo { 4.0 + f64::from(hi - p) / f64::from(hi - lo) * 40.0 } else { 4.0 };
        format!("{x:.1},{y:.1}")
    };
    let mut line: Vec<String> = points.iter().copied().map(place).collect();
    if line.len() == 1 {
        // A line of no length draws as a dot (round caps).
        line.push(line[0].clone());
    }
    Some(json!({
        "points": line.join(" "),
        "top": a.top.is_some(),
        "start": start.format("%y.%m").to_string(),
        "end": today.format("%y.%m").to_string(),
        "label": format!("{name} 전용 {}㎡ 월별 중위 매매가, {}부터 {}까지.{}", a.key, start.format("%Y년 %-m월"), today.format("%Y년 %-m월"),
            a.top.as_ref().map(|t| format!(" 점선은 최고가 {}", won_text(t.p as i64))).unwrap_or_default()),
    }))
}

/// Deals of a complex whose first sighting is known, newest sighting first,
/// each against the brokered deal before it. The page picks those since the
/// last visit.
fn new_deals(trades: &[TradePt]) -> Vec<Value> {
    let mut fresh: Vec<&TradePt> = trades.iter().filter(|t| t.s.is_some() && !t.c && !t.b).collect();
    fresh.sort_by(|a, b| (b.s, b.d, b.p).cmp(&(a.s, a.d, a.p)));
    fresh
        .iter()
        .take(SAVED_NEWS)
        .map(|t| {
            let prev = trades
                .iter()
                .filter(|p| !p.c && !p.b && !p.x && area_key(p.a) == area_key(t.a) && p.d < t.d)
                .max_by_key(|p| (p.d, p.p))
                .filter(|_| !t.x);
            json!({
                "seen": t.s.map(|d| d.to_string()),
                "size": size(t.a, t.f),
                "price": eok(t.p as i64),
                "date": short_day(t.d),
                "direct": t.x,
                "diff": prev.map(|p| difference(t.p, p.p)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn row(id: i32, code: &str) -> Row {
        Row {
            id,
            region_code: code.into(),
            sido: "서울특별시".into(),
            region: "강남구".into(),
            apt_name: "은마".into(),
            deal_date: d("2026-12-10"),
            area: 84.43,
            floor: Some(5),
            price: 210000,
            prev_price: Some(205000),
            top_price: None,
            top_date: None,
            top_from: None,
        }
    }

    #[test]
    fn puts_rows_under_tabs() {
        // 40 deals in 서울, then one in 부산 and one in 제주.
        let mut rows: Vec<Row> = (0..40).map(|i| row(i, "11680")).collect();
        rows.push(row(40, "26110"));
        rows.push(row(41, "50110"));
        let (tabs, list) = tabbed(&rows);
        assert_eq!(tabs.iter().map(|t| t["count"].as_u64().unwrap()).collect::<Vec<_>>(), [42, 40, 0, 0, 1, 1]);
        assert_eq!((tabs[1]["count"].as_u64(), list.len()), (Some(40), 32));
        assert_eq!((list[0]["tabs"].as_str(), list[30]["tabs"].as_str(), list[31]["tabs"].as_str()), (Some("0 1"), Some("4"), Some("5")));
        assert_eq!(list.iter().filter(|r| r["open"] == true).count(), 10);
    }

    #[test]
    fn writes_differences() {
        assert_eq!(difference(210000, 205000), json!({"text": "+5,000", "dir": "up"}));
        assert_eq!(difference(190000, 202000)["text"], "-1억 2,000");
        assert_eq!(difference(1, 1)["text"], "같음");
        assert_eq!(day_text(d("2026-12-23")), "12월 23일(수)");
        assert_eq!(size(84.97, None), "84㎡");
    }

    #[test]
    fn splits_search_words() {
        assert_eq!(search_words(" 수원  자이아파트 "), ["%수원%", "%자이%"]);
        assert_eq!(search_words("100%"), ["%100\\%%"]);
        assert!(search_words("아파트").is_empty() && search_words("자").is_empty() && search_words("").is_empty());
    }

    #[test]
    fn lists_new_deals_of_a_complex() {
        let t = |date: &str, p: i32, seen: Option<&str>| TradePt {
            d: d(date),
            a: 84.43,
            f: Some(3),
            p,
            c: false,
            x: false,
            b: false,
            s: seen.map(d),
        };
        let direct = TradePt { x: true, ..t("2026-12-11", 100000, Some("2026-12-22")) };
        let cancelled = TradePt { c: true, ..t("2026-12-12", 300000, Some("2026-12-23")) };
        let out = new_deals(&[t("2026-12-15", 210000, Some("2026-12-23")), cancelled, direct, t("2026-11-01", 200000, None)]);
        assert_eq!(out.len(), 2);
        // Against the brokered deal before it, not the 직거래 in between.
        assert_eq!((out[0]["seen"].as_str(), out[0]["diff"]["text"].as_str()), (Some("2026-12-23"), Some("+1억")));
        assert_eq!((out[1]["direct"].as_bool(), out[1]["diff"].is_null()), (Some(true), true));
    }
}
