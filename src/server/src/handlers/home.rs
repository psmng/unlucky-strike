use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Value, json};

use crate::app::{HandlerResult, Req, Shared, render, text};
use crate::catalog;
use crate::fx::fmt_num;
use crate::handlers::blog::{PostItem, load_post_items};
use crate::handlers::markets::{self, Series};
use crate::handlers::{monitor, priceindex};
use crate::holidays;
use crate::routes::reverse;
use crate::util::{kst, today_kst};

pub async fn page(app: &Shared, req: Req, template: &str) -> HandlerResult {
    render(app, &req, template, json!({})).await
}

pub fn plain(app: &Shared, template: &str, content_type: &'static str) -> HandlerResult {
    let body = app.env.get_template(template)?.render(())?;
    Ok(text(content_type, body))
}

/// Tiles under "자주 찾는 도구": what people search for most (Search Console
/// and season), not the catalog's popular flags, which also drive sidebars.
const HOME_TOOLS: &[&str] = &[
    "salary_calculator",
    "exchange_rate",
    "loan_calculator",
    "public_holidays",
    "year_end_tax_calculator",
    "car_tax_calculator",
    "age_calculator",
    "date_calculator",
    "apt_trade",
    "character_counter",
    "image_compressor",
    "pdf_tools",
];

/// "새로 생긴 서비스", newest first. Names missing from the catalog (a tool
/// still on its way, like the lunar converter) are skipped.
const RECENT_TOOLS: &[&str] = &[
    "lunar_converter",
    "us_economy",
    "apt_trade",
    "apt_subscription",
    "us_interest_rates",
    "public_holidays",
    "year_end_tax_calculator",
    "birth_economy",
];

/// Lunar/solar converter (takes ?d=YYYY-MM-DD); linked from the 오늘 box and
/// the birthday form once it is in the catalog.
const LUNAR_TOOL: &str = "lunar_converter";

const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

fn tool_views(names: &[&str]) -> Vec<catalog::ToolView> {
    names.iter().filter_map(|n| catalog::all_tools().find(|t| t.url_name == *n && t.arg.is_none())).map(|t| t.view()).collect()
}

fn tool_url(name: &str) -> Option<String> {
    catalog::all_tools().find(|t| t.url_name == name && t.arg.is_none()).map(|t| t.url())
}

fn md(d: NaiveDate) -> String {
    format!("{}.{} ({})", d.month(), d.day(), WEEKDAYS[d.weekday().num_days_from_monday() as usize])
}

/// Upcoming holidays from today, consecutive days joined into one break:
/// (first day, last day, name). The name is the first day that is not a
/// "연휴" or 대체공휴일 day ("설날" for 설날 연휴·설날·설날 연휴·대체공휴일).
pub fn holiday_breaks(today: NaiveDate, limit: usize) -> Vec<(NaiveDate, NaiveDate, &'static str)> {
    let days: Vec<(NaiveDate, &'static str, holidays::Kind)> = [today.year(), today.year() + 1]
        .iter()
        .filter_map(|y| holidays::table(*y).map(|t| (*y, t)))
        .flat_map(|(y, t)| t.iter().filter_map(move |h| NaiveDate::from_ymd_opt(y, h.month, h.day).map(|d| (d, h.name, h.kind))))
        .filter(|(d, _, _)| *d >= today)
        .collect();
    let mut out: Vec<(NaiveDate, NaiveDate, &'static str, bool)> = Vec::new();
    for (d, name, kind) in days {
        let main = kind != holidays::Kind::Substitute && !name.ends_with("연휴");
        match out.last_mut() {
            Some(last) if d - last.1 == Duration::days(1) => {
                last.1 = d;
                if main && !last.3 {
                    last.2 = name;
                    last.3 = true;
                }
            }
            _ => out.push((d, d, name, main)),
        }
        if out.len() > limit {
            break;
        }
    }
    out.truncate(limit);
    out.into_iter().map(|(a, b, n, _)| (a, b, n)).collect()
}

/// One row of "다가오는 일정".
fn event(date: NaiveDate, end: Option<NaiveDate>, kind: &str, title: &str, url: String, today: NaiveDate) -> (NaiveDate, Value) {
    let days = (date - today).num_days();
    let when = match end {
        Some(e) if e != date => format!("{}~{}.{}", md(date), e.month(), e.day()),
        _ => md(date),
    };
    let dday = match days {
        1.. => format!("D-{days}"),
        0 => "오늘".to_string(),
        _ => "진행 중".to_string(),
    };
    (date.max(today), json!({"when": when, "kind": kind, "title": title, "url": url, "dday": dday, "soon": days <= 3}))
}

/// IPO and apartment 청약 subscriptions, holidays and US releases, by date.
async fn schedule(db: &sqlx::PgPool, today: NaiveDate) -> anyhow::Result<Vec<Value>> {
    let mut events: Vec<(NaiveDate, Value)> = Vec::new();
    let ipos: Vec<(String, String, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT company_name, corp_code, subscription_start, subscription_end FROM projects_ipoevent
         WHERE subscription_end >= $1 ORDER BY subscription_start, company_name LIMIT 4",
    )
    .bind(today)
    .fetch_all(db)
    .await?;
    for (name, corp_code, start, end) in ipos {
        let url = reverse("ipo_detail", &[corp_code]).unwrap_or_default();
        events.push(event(start, Some(end), "공모주", &name, url, today));
    }
    let subs: Vec<(String, String, String, Option<NaiveDate>, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT pblanc_no, house_name, area_name, coalesce(special_start, receipt_start), coalesce(receipt_end, receipt_start, special_end)
         FROM projects_aptsubscription
         WHERE category = 'apt' AND coalesce(receipt_end, receipt_start, special_end) >= $1
         ORDER BY coalesce(special_start, receipt_start), house_name LIMIT 4",
    )
    .bind(today)
    .fetch_all(db)
    .await?;
    for (no, name, area, first, last) in subs {
        let Some(first) = first.or(last) else { continue };
        let url = reverse("apt_subscription_detail", &[no]).unwrap_or_default();
        events.push(event(first, last, "청약", &format!("[{area}] {name}"), url, today));
    }
    let holiday_url = reverse("public_holidays", &[]).unwrap_or_default();
    for (first, last, name) in holiday_breaks(today, 2) {
        events.push(event(first, Some(last), "공휴일", name, holiday_url.clone(), today));
    }
    let us_url = reverse("us_economy", &[]).unwrap_or_default();
    for r in crate::handlers::useconomy::upcoming_releases(db, today).await?.into_iter().take(2) {
        if let Some(d) = r["next_date"].as_str().and_then(|d| d.parse::<NaiveDate>().ok()) {
            events.push(event(d, None, "미국 지표", &format!("{} 발표", r["name"].as_str().unwrap_or("")), us_url.clone(), today));
        }
    }
    events.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(events.into_iter().take(9).map(|e| e.1).collect())
}

/// 매매·전세 weekly change for 전국, 수도권 and 서울 (한국부동산원 R-ONE).
async fn weekly_prices(db: &sqlx::PgPool) -> anyhow::Result<Value> {
    let rows: Vec<(String, String, String, String, f64)> = sqlx::query_as(
        "SELECT a.name, p.kind, p.week, p.week_label, p.value::float8
         FROM projects_priceindex p JOIN projects_priceindex_area a ON a.cls_id = p.cls_id
         WHERE a.depth = 0 AND a.name IN ('전국', '수도권', '서울') AND p.kind IN ('sale', 'jeonse')
           AND p.week IN (SELECT DISTINCT week FROM projects_priceindex WHERE kind = 'sale' ORDER BY week DESC LIMIT 2)
         ORDER BY a.sort_order, p.week",
    )
    .fetch_all(db)
    .await?;
    let Some(latest) = rows.iter().map(|r| r.2.clone()).max() else { return Ok(Value::Null) };
    let label = rows.iter().find(|r| r.2 == latest).map(|r| priceindex::label(&r.2, &r.3)).unwrap_or_default();
    let mut names: Vec<&str> = Vec::new();
    for r in &rows {
        if !names.contains(&r.0.as_str()) {
            names.push(&r.0);
        }
    }
    let chg = |name: &str, kind: &str| -> Value {
        let s: Vec<f64> = rows.iter().filter(|r| r.0 == name && r.1 == kind).map(|r| r.4).collect();
        match s.as_slice() {
            [from, to] => priceindex::change_view(priceindex::change(*from, *to)),
            _ => Value::Null,
        }
    };
    let list: Vec<Value> = names.iter().map(|n| json!({"name": n, "sale": chg(n, "sale"), "jeonse": chg(n, "jeonse")})).collect();
    Ok(json!({"week": label, "rows": list}))
}

/// Korean and US policy rates (latest) for the rates box.
fn policy_rates(data: &std::collections::HashMap<String, Series>) -> Vec<Value> {
    [("ir_base", "한국 기준금리", "interest_rates"), ("us_fed_upper", "미국 기준금리(상단)", "us_interest_rates")]
        .iter()
        .filter_map(|(m, label, route)| {
            let (date, v) = *data.get(*m)?.last()?;
            Some(json!({"label": label, "value": fmt_num(v, 2), "who": format!("{} 기준", date.format("%m.%d")), "url": reverse(route, &[]).unwrap_or_default()}))
        })
        .collect()
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let db = &app.db;
    let today = today_kst();
    let ids: Vec<(i64,)> =
        sqlx::query_as("SELECT id::int8 FROM blog_post WHERE status = 1 ORDER BY created_on DESC, id DESC LIMIT 8").fetch_all(db).await?;
    let latest_posts: Vec<PostItem> = load_post_items(db, &ids.iter().map(|r| r.0).collect::<Vec<_>>()).await?;
    let galleries: Vec<(String, String, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as("SELECT title, slug, created_at FROM gallery_gallery ORDER BY created_at DESC, id DESC LIMIT 6")
            .fetch_all(db)
            .await?;
    let latest_galleries: Vec<_> = galleries
        .into_iter()
        .map(|(title, slug, created_at)| json!({"title": title, "slug": slug, "created_at": kst(&created_at)}))
        .collect();

    // Market strip and policy rates: about 100 days of 9 series, one query.
    let mut metrics = monitor::headline_metrics();
    metrics.push("us_fed_upper");
    let data = markets::load_series(db, &metrics, today - Duration::days(100)).await?;
    let headline = monitor::headline_rows(&data);
    let market_date = metrics.iter().filter_map(|m| data[*m].last().map(|p| p.0)).max();

    let year_end = NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap_or(today);
    let next_holiday =
        holiday_breaks(today, 1).first().map(|(d, _, name)| json!({"name": name, "date": md(*d), "days": (*d - today).num_days()}));
    let lunar_url = tool_url(LUNAR_TOOL);
    let jinx_today = reverse("jinx_day", &[crate::jinx::day_slug(today.month(), today.day())]).unwrap_or_default();

    render(
        app,
        &req,
        "home_index.html",
        json!({
            "home_tools": tool_views(HOME_TOOLS),
            "recent_tools": tool_views(RECENT_TOOLS),
            "originals": catalog::originals(),
            "latest_posts": latest_posts,
            "latest_galleries": latest_galleries,
            "headline": headline,
            "market_date": market_date.map(md),
            "rates": policy_rates(&data),
            "products": monitor::best_products(db).await?,
            "weekly": weekly_prices(db).await?,
            "schedule": schedule(db, today).await?,
            "today": {
                "iso": today.to_string(),
                "text": format!("{}년 {}월 {}일 {}요일", today.year(), today.month(), today.day(),
                                WEEKDAYS[today.weekday().num_days_from_monday() as usize]),
                "md": format!("{}월 {}일", today.month(), today.day()),
                "year_left": (year_end - today).num_days(),
                "next_holiday": next_holiday,
                "lunar_url": lunar_url,
                "jinx_url": jinx_today,
            },
        }),
    )
    .await
}

pub async fn search(app: &Shared, req: Req) -> HandlerResult {
    let query: String = req.get("q").unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    let tools: Vec<_> = catalog::search_tools(&query);
    let mut posts: Vec<PostItem> = Vec::new();
    let mut complexes: Vec<Value> = Vec::new();
    if query.chars().count() > 1 {
        let pattern = crate::util::like_contains(&query);
        let ids: Vec<(i64,)> = sqlx::query_as(
            "SELECT id::int8 FROM blog_post WHERE status = 1 AND (title ILIKE $1 OR body ILIKE $1)
             ORDER BY created_on DESC, id DESC LIMIT 20",
        )
        .bind(&pattern)
        .fetch_all(&app.db)
        .await?;
        posts = load_post_items(&app.db, &ids.iter().map(|r| r.0).collect::<Vec<_>>()).await?;
        // 아파트 단지 by name ("은마", "헬리오시티"), busiest first.
        #[allow(clippy::type_complexity)]
        let rows: Vec<(i32, String, String, String, String, String, i32, i32)> = sqlx::query_as(
            "SELECT c.id, c.region_code, r.sido, r.name, c.dong, c.apt_name, c.trades_12m, c.rents_12m
             FROM projects_aptcomplex c JOIN projects_region r ON r.code = c.region_code AND r.active
             WHERE c.summary IS NOT NULL AND replace(c.apt_name, ' ', '') ILIKE $1
             ORDER BY c.trades_12m + c.rents_12m DESC, c.id LIMIT 20",
        )
        .bind(crate::util::like_contains(&query.replace(' ', "")))
        .fetch_all(&app.db)
        .await?;
        complexes = rows
            .iter()
            .map(|(id, code, sido, region, dong, apt, trades, rents)| {
                json!({
                    "url": crate::handlers::aptcomplex::url(code, *id), "name": apt,
                    "place": format!("{} {} {}", crate::handlers::realestate::short_sido(sido), region, dong),
                    "trades": trades, "rents": rents,
                })
            })
            .collect();
    }
    let tool_results: Vec<_> = tools.into_iter().map(|(t, category)| (t, json!({"title": category}))).collect();
    render(
        app,
        &req,
        "site_search.html",
        json!({
            "search_query": query,
            "tool_results": tool_results,
            "post_results": posts,
            "complex_results": complexes,
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn holiday_breaks_join_consecutive_days() {
        let b = holiday_breaks(d("2027-01-02"), 3);
        assert_eq!(b[0], (d("2027-02-06"), d("2027-02-09"), "설날"));
        assert_eq!(b[1], (d("2027-03-01"), d("2027-03-01"), "3·1절"));
        assert_eq!(b[2], (d("2027-05-01"), d("2027-05-01"), "노동절"));
        // 12월: next year's table.
        assert_eq!(holiday_breaks(d("2026-12-12"), 1)[0].2, "신정(1월 1일)");
        // Substitute days stay with the holiday they follow.
        let b = holiday_breaks(d("2027-07-18"), 1);
        assert_eq!(b[0], (d("2027-07-19"), d("2027-07-19"), "대체공휴일(제헌절)"));
    }

    #[test]
    fn home_tool_names_exist() {
        for name in HOME_TOOLS.iter().chain(RECENT_TOOLS.iter().filter(|n| **n != LUNAR_TOOL)) {
            assert!(tool_url(name).is_some(), "{name}");
        }
        assert_eq!(tool_views(HOME_TOOLS).len(), 12);
    }
}
