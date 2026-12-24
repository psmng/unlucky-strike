//! 주간 아파트 가격동향 views (한국부동산원 weekly 매매·전세 indices stored
//! by `jobs::price_index`) for the 실거래가 pages and the finance hub.
//! Changes are computed from the published indices, which R-ONE gives
//! unrounded, so they match the board's weekly change rates.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::fx::fmt_num;

/// Areas shown as summary rows, in this order, matched by R-ONE area name.
pub const SUMMARY: &[&str] = &[
    "전국",
    "수도권",
    "지방",
    "서울",
    "경기",
    "인천",
    "부산",
    "대구",
    "광주",
    "대전",
    "울산",
    "세종",
    "강원",
    "충북",
    "충남",
    "전북",
    "전남",
    "경북",
    "경남",
    "제주",
];

/// One point: (week id YYYYWW, label, index).
pub type Point = (String, String, f64);

/// Percent change from `from` to `to`, rounded to 2 decimals.
pub fn change(from: f64, to: f64) -> Option<f64> {
    (from > 0.0).then(|| ((to / from - 1.0) * 10000.0).round() / 100.0)
}

/// {text: "+0.12%", dir} for a change, or null.
pub fn change_view(c: Option<f64>) -> Value {
    match c {
        Some(c) => {
            let dir = if c > 0.0 {
                "up"
            } else if c < 0.0 {
                "down"
            } else {
                "flat"
            };
            let sign = if c > 0.0 { "+" } else { "" };
            json!({"text": format!("{sign}{}%", fmt_num(c, 2)), "dir": dir, "value": c})
        }
        None => Value::Null,
    }
}

/// "2026년 49주" from a week id when R-ONE gave no label.
pub fn label(week: &str, label: &str) -> String {
    if !label.is_empty() {
        return label.to_string();
    }
    match (week.get(..4), week.get(4..).and_then(|w| w.parse::<u32>().ok())) {
        (Some(y), Some(w)) => format!("{y}년 {w}주"),
        _ => week.to_string(),
    }
}

/// Weekly, 4-week, year-to-date and 52-week changes of an ascending series.
pub fn summary(series: &[Point]) -> Value {
    let Some((week, lbl, last)) = series.last() else { return Value::Null };
    let back = |n: usize| series.len().checked_sub(n + 1).map(|i| series[i].2);
    let year = week.get(..4).unwrap_or("");
    let ytd_base = series.iter().rev().find(|p| p.0.get(..4).is_some_and(|y| y < year)).map(|p| p.2);
    json!({
        "week": label(week, lbl),
        "value": fmt_num(*last, 2),
        "w1": change_view(back(1).and_then(|b| change(b, *last))),
        "w4": change_view(back(4).and_then(|b| change(b, *last))),
        "ytd": change_view(ytd_base.and_then(|b| change(b, *last))),
        "y1": change_view(back(52).and_then(|b| change(b, *last))),
    })
}

/// Weekly changes of the last `n` weeks whose id starts with `prefix` (a
/// year, or "" for any), newest first.
pub fn recent_weeks(sale: &[Point], jeonse: &[Point], n: usize, prefix: &str) -> Vec<Value> {
    let jeonse: HashMap<&str, f64> = jeonse.iter().map(|p| (p.0.as_str(), p.2)).collect();
    let prev_j = |i: usize| i.checked_sub(1).and_then(|j| jeonse.get(sale[j].0.as_str()).copied());
    (1..sale.len())
        .rev()
        .filter(|i| sale[*i].0.starts_with(prefix))
        .take(n)
        .map(|i| {
            let (week, lbl, v) = &sale[i];
            let j = jeonse.get(week.as_str()).copied();
            json!({
                "week": label(week, lbl),
                "sale": change_view(change(sale[i - 1].2, *v)),
                "jeonse": change_view(match (prev_j(i), j) { (Some(a), Some(b)) => change(a, b), _ => None }),
            })
        })
        .collect()
}

/// Chart spans in weeks; everything stored follows as "전체".
const SPANS: &[(usize, &str, &str)] = &[(52, "1y", "1년"), (156, "3y", "3년"), (260, "5y", "5년")];
/// Most points per chart line; longer series are thinned.
const CHART_POINTS: usize = 260;

/// Cumulative change since the first of `weeks` (ascending week ids) for
/// each named series, on one scale in a 600x200 box. None without two weeks.
fn chart(key: &str, name: &str, weeks: &[(&str, String)], series: &[(&str, HashMap<&str, f64>)]) -> Option<Value> {
    let last = weeks.len().checked_sub(1).filter(|n| *n > 0)?;
    let step = weeks.len().div_ceil(CHART_POINTS);
    // (line number, name, [(week number, change)]) of the series with data.
    let lines: Vec<(usize, &str, Vec<(usize, f64)>)> = series
        .iter()
        .enumerate()
        .filter_map(|(n, (name, values))| {
            let base = weeks.iter().find_map(|w| values.get(w.0)).copied().filter(|b| *b > 0.0)?;
            let points = (0..=last)
                .filter(|i| (last - i) % step == 0)
                .filter_map(|i| values.get(weeks[i].0).map(|v| (i, (v / base - 1.0) * 100.0)))
                .collect::<Vec<_>>();
            (!points.is_empty()).then_some((n, *name, points))
        })
        .collect();
    let all = || lines.iter().flat_map(|l| l.2.iter().map(|p| p.1));
    let (lo, hi) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
    if lines.is_empty() {
        return None;
    }
    let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 0.5, hi + 0.5) };
    let view = |v: f64| change_view(Some((v * 100.0).round() / 100.0));
    Some(json!({
        "key": key, "label": name, "start": weeks[0].1, "end": weeks[last].1,
        "high": view(hi)["text"], "low": view(lo)["text"],
        "lines": lines.iter().map(|(n, name, points)| json!({
            "name": name, "class": format!("ir-s{n}"), "change": points.last().map(|p| view(p.1)),
            "points": points.iter()
                .map(|(i, v)| format!("{:.1},{:.1}", *i as f64 / last as f64 * 600.0, 200.0 - (v - lo) / (hi - lo) * 200.0))
                .collect::<Vec<_>>().join(" "),
        })).collect::<Vec<_>>(),
    }))
}

/// Change over each calendar year of an ascending series: from the last week
/// of the year before, or for the first year from the first stored week,
/// whose label comes with it.
fn yearly(series: &[Point]) -> BTreeMap<&str, (Option<f64>, Option<String>)> {
    let mut out = BTreeMap::new();
    let mut before: Option<&Point> = None;
    for weeks in series.chunk_by(|a, b| a.0.get(..4) == b.0.get(..4)) {
        let (first, last) = (&weeks[0], &weeks[weeks.len() - 1]);
        let since = before.is_none().then(|| label(&first.0, &first.1));
        out.insert(first.0.get(..4).unwrap_or(""), (change(before.unwrap_or(first).2, last.2), since));
        before = Some(last);
    }
    out
}

/// Everything stored for one area by period: charts of the cumulative
/// change, the change over each year (newest first) and, when `year` is one
/// of them, its weekly changes. Series are ascending. Null without data.
pub fn by_period(sale: &[Point], jeonse: &[Point], year: Option<&str>) -> Value {
    let weeks: BTreeMap<&str, String> = jeonse.iter().chain(sale).map(|p| (p.0.as_str(), label(&p.0, &p.1))).collect();
    let weeks: Vec<(&str, String)> = weeks.into_iter().collect();
    let lines: [(&str, HashMap<&str, f64>); 2] =
        [("매매", sale.iter().map(|p| (p.0.as_str(), p.2)).collect()), ("전세", jeonse.iter().map(|p| (p.0.as_str(), p.2)).collect())];
    let mut charts: Vec<Value> = SPANS
        .iter()
        .filter(|(n, _, _)| weeks.len() > n + 1)
        .filter_map(|(n, key, name)| chart(key, name, &weeks[weeks.len() - n - 1..], &lines))
        .collect();
    charts.extend(chart("all", "전체", &weeks, &lines));
    if charts.is_empty() {
        return Value::Null;
    }
    let (sale_years, jeonse_years) = (yearly(sale), yearly(jeonse));
    let mut years: Vec<&str> = sale_years.keys().chain(jeonse_years.keys()).copied().collect();
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();
    let year = year.filter(|y| years.contains(y));
    let of = |m: &BTreeMap<&str, (Option<f64>, Option<String>)>, y: &str| change_view(m.get(y).and_then(|c| c.0));
    json!({
        "charts": charts,
        "years": years.iter().map(|y| json!({
            "year": y, "sale": of(&sale_years, y), "jeonse": of(&jeonse_years, y),
            "since": sale_years.get(y).or_else(|| jeonse_years.get(y)).and_then(|c| c.1.clone()),
        })).collect::<Vec<_>>(),
        "year": year,
        "weeks": year.map(|y| recent_weeks(sale, jeonse, usize::MAX, y)),
    })
}

/// [`by_period`] of a 시도 or wider area ([`SUMMARY`]) by name, 전국 when it
/// is not one, with the names to choose from. Null without data.
pub async fn area_period(db: &PgPool, name: Option<&str>, year: Option<&str>) -> anyhow::Result<Value> {
    let areas: Vec<(String, String)> =
        sqlx::query_as("SELECT cls_id, name FROM projects_priceindex_area WHERE name = ANY($1) ORDER BY depth, sort_order")
            .bind(SUMMARY)
            .fetch_all(db)
            .await?;
    let areas: Vec<&(String, String)> = SUMMARY.iter().filter_map(|n| areas.iter().find(|a| a.1 == *n)).collect();
    let Some((cls_id, name)) = name.and_then(|n| areas.iter().find(|a| a.1 == n)).or(areas.first()) else { return Ok(Value::Null) };
    let mut period = by_period(&series(db, "sale", cls_id).await?, &series(db, "jeonse", cls_id).await?, year);
    if !period.is_null() {
        period["name"] = json!(name);
        period["areas"] = json!(areas.iter().map(|a| &a.1).collect::<Vec<_>>());
    }
    Ok(period)
}

/// Every stored week of an area, ascending.
async fn series(db: &PgPool, kind: &str, cls_id: &str) -> anyhow::Result<Vec<Point>> {
    Ok(sqlx::query_as("SELECT week, week_label, value::float8 FROM projects_priceindex WHERE kind = $1 AND cls_id = $2 ORDER BY week")
        .bind(kind)
        .bind(cls_id)
        .fetch_all(db)
        .await?)
}

/// The weekly index box for one 시군구: its own area, or its 시도 when the
/// weekly survey does not cover the district, with `period` as in
/// [`by_period`]. Null without data.
pub async fn for_region(db: &PgPool, code: &str, short_sido: &str, year: Option<&str>) -> anyhow::Result<Value> {
    let own: Option<(String, String)> =
        sqlx::query_as("SELECT cls_id, name FROM projects_priceindex_area WHERE region_code = $1 ORDER BY depth LIMIT 1")
            .bind(code)
            .fetch_optional(db)
            .await?;
    let (area, fallback) = match own {
        Some(a) => (Some(a), false),
        None => (
            sqlx::query_as("SELECT cls_id, name FROM projects_priceindex_area WHERE name = $1 ORDER BY depth, sort_order LIMIT 1")
                .bind(short_sido)
                .fetch_optional(db)
                .await?,
            true,
        ),
    };
    let Some((cls_id, name)) = area else { return Ok(Value::Null) };
    let sale = series(db, "sale", &cls_id).await?;
    let jeonse = series(db, "jeonse", &cls_id).await?;
    if sale.is_empty() && jeonse.is_empty() {
        return Ok(Value::Null);
    }
    Ok(json!({
        "name": name,
        "fallback": fallback,
        "sale": summary(&sale),
        "jeonse": summary(&jeonse),
        "weeks": recent_weeks(&sale, &jeonse, 8, ""),
        "period": by_period(&sale, &jeonse, year),
    }))
}

/// Summary rows (전국, 수도권, 시도 ...) and the 시군구 that moved most in the
/// latest week, for the 실거래가 hub and the finance hub. Null without data.
pub async fn overview(db: &PgPool, movers: usize) -> anyhow::Result<Value> {
    let weeks: Vec<(String, String)> = sqlx::query_as(
        "SELECT week, max(week_label) FROM projects_priceindex WHERE kind = 'sale' GROUP BY week ORDER BY week DESC LIMIT 60",
    )
    .fetch_all(db)
    .await?;
    let Some((latest, latest_label)) = weeks.first().cloned() else { return Ok(Value::Null) };
    let pick = |n: usize| weeks.get(n).map(|w| w.0.clone());
    let year = &latest[..4.min(latest.len())];
    let ytd = weeks.iter().find(|w| w.0.get(..4).is_some_and(|y| y < year)).map(|w| w.0.clone());
    let wanted: Vec<String> = [Some(latest.clone()), pick(1), pick(4), ytd.clone(), pick(52)].into_iter().flatten().collect();
    let rows: Vec<(String, String, String, f64)> = sqlx::query_as(
        "SELECT kind, cls_id, week, value::float8 FROM projects_priceindex WHERE kind IN ('sale', 'jeonse') AND week = ANY($1)",
    )
    .bind(&wanted)
    .fetch_all(db)
    .await?;
    let value: HashMap<(&str, &str, &str), f64> = rows.iter().map(|(k, c, w, v)| ((k.as_str(), c.as_str(), w.as_str()), *v)).collect();
    let chg = |kind: &str, cls: &str, base: &Option<String>| -> Option<f64> {
        let now = value.get(&(kind, cls, latest.as_str()))?;
        let from = value.get(&(kind, cls, base.as_deref()?))?;
        change(*from, *now)
    };
    let areas: Vec<(String, String, String, Option<String>, i16)> =
        sqlx::query_as("SELECT cls_id, name, full_name, region_code, depth FROM projects_priceindex_area ORDER BY depth, sort_order")
            .fetch_all(db)
            .await?;
    let codes: Vec<String> = areas.iter().filter_map(|a| a.3.clone()).collect();
    let names: HashMap<String, (String, String)> =
        sqlx::query_as::<_, (String, String, String)>("SELECT code, sido, name FROM projects_region WHERE code = ANY($1)")
            .bind(&codes)
            .fetch_all(db)
            .await?
            .into_iter()
            .map(|(c, s, n)| (c, (s, n)))
            .collect();
    let row = |cls: &str, name: String, url: Option<String>| {
        json!({
            "name": name, "url": url,
            "sale": change_view(chg("sale", cls, &pick(1))),
            "sale4": change_view(chg("sale", cls, &pick(4))),
            "sale_ytd": change_view(chg("sale", cls, &ytd)),
            "sale_y1": change_view(chg("sale", cls, &pick(52))),
            "jeonse": change_view(chg("jeonse", cls, &pick(1))),
            "jeonse_ytd": change_view(chg("jeonse", cls, &ytd)),
        })
    };
    let summary: Vec<Value> = SUMMARY
        .iter()
        .filter_map(|n| areas.iter().find(|a| a.1 == *n))
        .map(|a| row(&a.0, a.1.clone(), None))
        .filter(|r| !r["sale"].is_null() || !r["jeonse"].is_null())
        .collect();
    let mut districts: Vec<(f64, Value)> = areas
        .iter()
        .filter_map(|a| {
            let code = a.3.as_ref()?;
            let (sido, name) = names.get(code)?;
            let c = chg("sale", &a.0, &pick(1))?;
            let url = crate::routes::reverse("apt_trade_region", std::slice::from_ref(code));
            Some((c, row(&a.0, format!("{} {}", crate::handlers::realestate::short_sido(sido), name), url)))
        })
        .collect();
    districts.sort_by(|a, b| b.0.total_cmp(&a.0));
    districts.dedup_by(|a, b| a.1["url"] == b.1["url"]);
    let up: Vec<Value> = districts.iter().take(movers).filter(|d| d.0 > 0.0).map(|d| d.1.clone()).collect();
    let down: Vec<Value> = districts.iter().rev().take(movers).filter(|d| d.0 < 0.0).map(|d| d.1.clone()).collect();
    let fetched: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_priceindex WHERE week = $1").bind(&latest).fetch_optional(db).await?;
    Ok(json!({
        "week": label(&latest, &latest_label),
        "summary": summary,
        "up": up,
        "down": down,
        "districts": districts.len(),
        "fetched_at": fetched.map(|(t,)| t.with_timezone(&*crate::util::KST).format("%m-%d %H:%M").to_string()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(week: &str, v: f64) -> Point {
        (week.to_string(), String::new(), v)
    }

    #[test]
    fn computes_weekly_changes() {
        assert_eq!(change(100.0, 100.12), Some(0.12));
        assert_eq!(change(102.841913569288, 102.75), Some(-0.09));
        assert_eq!(change(0.0, 1.0), None);
        let s: Vec<Point> = vec![p("202551", 99.0), p("202552", 100.0), p("202601", 100.5), p("202602", 101.0), p("202603", 101.0)];
        let v = summary(&s);
        assert_eq!(v["week"], "2026년 3주");
        assert_eq!(v["w1"]["text"], "0.00%");
        assert_eq!(v["w4"]["text"], "+2.02%");
        assert_eq!(v["ytd"]["text"], "+1.00%", "against the last week of 2025");
        assert!(v["y1"].is_null());
        assert!(summary(&[]).is_null());
        let j: Vec<Point> = vec![p("202602", 100.0), p("202603", 100.3)];
        let weeks = recent_weeks(&s, &j, 2, "");
        assert_eq!(weeks.len(), 2);
        assert_eq!(weeks[0]["jeonse"]["text"], "+0.30%");
        assert_eq!(weeks[1]["sale"]["text"], "+0.50%");
        assert!(weeks[1]["jeonse"].is_null());
        assert_eq!(label("202649", "2026년 12월 2주"), "2026년 12월 2주");
    }

    /// `n` weeks from 2024 week 1, 52 a year, each `step` above the last.
    fn weeks(n: usize, step: f64) -> Vec<Point> {
        (0..n).map(|i| p(&format!("{}{:02}", 2024 + i / 52, i % 52 + 1), 100.0 + step * i as f64)).collect()
    }

    #[test]
    fn splits_history_by_period() {
        let (sale, jeonse) = (weeks(120, 0.1), weeks(120, -0.05));
        let v = by_period(&sale, &jeonse, Some("2025"));
        let keys = |v: &Value| v["charts"].as_array().unwrap().iter().map(|c| c["key"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(keys(&v), ["1y", "all"], "no three-year chart from 120 weeks");
        let all = &v["charts"][1];
        assert_eq!((all["start"].as_str(), all["end"].as_str()), (Some("2024년 1주"), Some("2026년 16주")));
        assert_eq!((all["high"].as_str(), all["low"].as_str()), (Some("+11.90%"), Some("-5.95%")));
        assert_eq!(all["lines"][1]["change"]["text"], "-5.95%");
        // The one-year chart starts from the week 52 weeks ago.
        assert_eq!(v["charts"][0]["start"], "2025년 16주");
        // Years: the first from its first week, the others from the last week of the year before.
        let years = v["years"].as_array().unwrap();
        assert_eq!(years.iter().map(|y| y["year"].as_str().unwrap()).collect::<Vec<_>>(), ["2026", "2025", "2024"]);
        assert_eq!((years[2]["sale"]["text"].as_str(), years[2]["since"].as_str()), (Some("+5.10%"), Some("2024년 1주")));
        assert_eq!(years[1]["sale"]["text"], "+4.95%", "110.3 / 105.1");
        assert!(years[1]["since"].is_null());
        // The chosen year, week by week; its first week against the year before.
        let chosen = v["weeks"].as_array().unwrap();
        assert_eq!((chosen.len(), chosen[51]["week"].as_str()), (52, Some("2025년 1주")));
        assert_eq!(chosen[51]["sale"]["text"], "+0.10%");
        assert!(by_period(&sale, &jeonse, Some("1999"))["weeks"].is_null());
        assert!(by_period(&[], &[], None).is_null());
    }

    #[test]
    fn long_and_one_sided_history() {
        let sale = weeks(700, 0.01);
        let v = by_period(&sale, &[], None);
        let charts = v["charts"].as_array().unwrap();
        assert_eq!(charts.len(), 4);
        let points = |c: &Value| c["lines"][0]["points"].as_str().unwrap().split(' ').map(str::to_string).collect::<Vec<_>>();
        assert!(charts.iter().all(|c| points(c).len() <= CHART_POINTS && c["lines"].as_array().unwrap().len() == 1));
        assert!(points(&charts[3]).last().unwrap().starts_with("600.0,"), "the latest week is always drawn");
        assert!(v["years"][0]["jeonse"].is_null());
    }
}
