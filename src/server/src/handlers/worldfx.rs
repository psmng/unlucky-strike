//! /projects/real-exchange-rate/ 실질실효환율 순위, and the 환율 진단 box on
//! the currency pages: real value, policy rate gap with Korea and futures
//! positions, from series stored by `jobs::world`.
//!
//! The index is 2020 = 100 for every economy, so its level only compares a
//! currency with its own 2020. What the pages lead with is where the latest
//! month stands in the currency's own history. Everything is worded as a
//! description of the past, not as a forecast.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{Duration, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::fx::{self, Currency, fmt_num, signed};
use crate::handlers::markets::load_series;
use crate::handlers::monitor::on_or_before;
use crate::handlers::rates::chart;
use crate::util::today_kst;
use crate::world::{self, AREAS, Position, Series};

/// Before the first value of any series here.
const EVER: NaiveDate = NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
/// Currencies at the top of the ranking page: (area, name). The first
/// [`LINES`] are also the lines of its chart.
const HEADLINE: &[(&str, &str)] = &[("KR", "원화"), ("JP", "엔화"), ("US", "달러"), ("CN", "위안화"), ("XM", "유로"), ("GB", "파운드")];
const LINES: usize = 4;
/// Rows of the "most risen / fallen in a year" lists.
const MOVERS: usize = 5;

fn month(d: NaiveDate) -> String {
    d.format("%Y.%m").to_string()
}

fn month_text(d: NaiveDate) -> String {
    d.format("%Y년 %-m월").to_string()
}

fn change(value: Option<f64>) -> Value {
    value.map(|v| json!({"text": format!("{}%", signed(v, 1)), "dir": direction(v)})).unwrap_or_default()
}

fn direction(v: f64) -> &'static str {
    // As shown, with one decimal.
    match (v * 10.0).round() {
        r if r > 0.0 => "up",
        r if r < 0.0 => "down",
        _ => "flat",
    }
}

/// Place in the history, counted from the nearer end.
fn order_text(p: &Position) -> String {
    match (p.from_low, p.from_high) {
        (1, _) => "가장 낮은 수준".into(),
        (_, 1) => "가장 높은 수준".into(),
        (low, high) if low <= high => format!("낮은 순으로 {low}번째"),
        (_, high) => format!("높은 순으로 {high}번째"),
    }
}

fn position_view(p: &Position) -> Value {
    json!({
        "value": fmt_num(p.value, 2),
        "month": month(p.date), "month_text": month_text(p.date),
        "since": p.since.format("%Y").to_string(),
        "count": p.count,
        "order": order_text(p),
        "percentile": (p.percentile() * 10.0).round() / 10.0,
        "text": p.text(),
        "level": p.level(),
        "average": fmt_num(p.average, 1),
        "gap": format!("{}%", fmt_num(p.gap_from_average().abs(), 1)),
        "below": p.gap_from_average() < 0.0,
        "low": fmt_num(p.low.1, 2), "low_month": month_text(p.low.0),
        "high": fmt_num(p.high.1, 2), "high_month": month_text(p.high.0),
    })
}

/// Monthly lines since the start of the data, labelled by month.
fn month_chart(names: &[&str], series: &[&Series]) -> Option<Value> {
    let since = series.iter().filter_map(|s| s.first()).map(|p| p.0).min()?;
    let mut view = chart(names, series, &format!("{}년 이후 월별, 2020년 = 100", since.format("%Y")))?;
    for key in ["start", "end"] {
        let text = view[key].as_str().and_then(|t| t.get(..7)).map(|t| t.replace('-', "."));
        view[key] = json!(text);
    }
    Some(view)
}

/// "한국보다 1.75%p 낮음" for a rate against the Korean one.
fn gap_text(gap: f64) -> String {
    match (gap * 100.0).round() {
        r if r > 0.0 => format!("한국보다 {}%p 높음", fmt_num(gap, 2)),
        r if r < 0.0 => format!("한국보다 {}%p 낮음", fmt_num(-gap, 2)),
        _ => "한국과 같음".into(),
    }
}

fn policy_view(area: &world::Area, theirs: &Series, korea: &Series, today: NaiveDate) -> Option<Value> {
    let (&(date, rate), &(_, kr)) = (theirs.last()?, korea.last()?);
    let year_ago = today - Duration::days(365);
    let before = on_or_before(theirs, year_ago).zip(on_or_before(korea, year_ago)).map(|(a, b)| gap_text(a - b));
    Some(json!({
        "country": area.country, "us": area.code == "US", "bank": world::central_bank(area.code),
        "date": date.to_string(), "rate": fmt_num(rate, 2), "korea": fmt_num(kr, 2),
        "gap": gap_text(rate - kr), "year_ago": before,
    }))
}

fn futures_view(series: &Series, index: bool) -> Option<Value> {
    let &(date, net) = series.last()?;
    let before = series.len().checked_sub(2).map(|i| series[i].1);
    Some(json!({
        "index": index,
        "date": date.to_string(),
        "side": if net > 0.0 { "순매수" } else if net < 0.0 { "순매도" } else { "균형" },
        "contracts": fmt_num(net.abs(), 0),
        "change": before.map(|b| signed(net - b, 0)),
        "position": world::position(series).map(|p| json!({"text": p.text(), "since": p.since.format("%Y").to_string()})),
    }))
}

/// 환율 진단 of a currency page. Null when nothing is stored for it.
pub async fn diagnosis(db: &PgPool, cur: &Currency, today: NaiveDate) -> anyhow::Result<Value> {
    let Some(area) = world::area_of(cur.slug) else { return Ok(Value::Null) };
    let (reer, won) = (world::reer_metric(area.code), world::reer_metric("KR"));
    let futures = world::futures_metric(cur.slug).unwrap_or_default();
    // Rates of Korea and the US are daily rows, the BIS ones change points.
    let policy = world::policy_metric(area.code).unwrap_or_default();
    let (history, daily) = if area.code == "US" { ("", policy.as_str()) } else { (policy.as_str(), "") };
    let mut data = load_series(db, &[&reer, &won, &futures, history], EVER).await?;
    data.extend(load_series(db, &["ir_base", daily], today - Duration::days(400)).await?);
    let get = |metric: &str| data.get(metric).cloned().unwrap_or_default();

    let (theirs, ours) = (get(&reer), get(&won));
    let real = world::position(&theirs).zip(world::position(&ours)).map(|(p, w)| {
        json!({
            "own": position_view(&p), "won": position_view(&w),
            "chart": month_chart(&[cur.label, "원화"], &[&theirs, &ours]),
        })
    });
    let policy = policy_view(area, &get(&policy), &get("ir_base"), today);
    let futures = futures_view(&get(&futures), cur.slug == "usd");
    if real.is_none() && policy.is_none() && futures.is_none() {
        return Ok(Value::Null);
    }
    Ok(json!({"real": real, "policy": policy, "futures": futures}))
}

/// Everything the ranking page shows, from all stored series.
fn ranking(data: &HashMap<String, Series>) -> Value {
    struct Row {
        area: &'static world::Area,
        p: Position,
        year: Option<f64>,
        decade: Option<f64>,
    }
    let mut rows: Vec<Row> = AREAS
        .iter()
        .filter_map(|area| {
            let series = data.get(&world::reer_metric(area.code))?;
            let p = world::position(series)?;
            Some(Row { area, p, year: world::change_over_years(series, 1), decade: world::change_over_years(series, 10) })
        })
        .collect();
    let Some(latest) = rows.iter().map(|r| r.p.date).max() else { return Value::Null };
    rows.sort_by(|a, b| a.p.percentile().total_cmp(&b.p.percentile()).then(a.p.value.total_cmp(&b.p.value)));

    let page_of = |area: &world::Area| {
        let cur = fx::CURRENCIES.iter().find(|c| world::area_of(c.slug).is_some_and(|a| a.code == area.code))?;
        Some(cur.view().url)
    };
    let row_view = |rank: usize, r: &Row| {
        let mut view = position_view(&r.p);
        view["rank"] = json!(rank);
        view["code"] = json!(r.area.code);
        view["country"] = json!(r.area.country);
        view["currency"] = json!(r.area.currency);
        view["url"] = json!(page_of(r.area));
        view["y1"] = change(r.year);
        view["y10"] = change(r.decade);
        // Rank by the level itself, as the news counts it.
        view["level_rank"] = json!(rows.iter().filter(|o| o.p.value < r.p.value).count() + 1);
        view
    };
    let table: Vec<Value> = rows.iter().enumerate().map(|(i, r)| row_view(i + 1, r)).collect();
    let figures: Vec<Value> = HEADLINE
        .iter()
        .filter_map(|(code, name)| {
            let mut view = table.iter().find(|r| r["code"] == *code)?.clone();
            view["name"] = json!(name);
            Some(view)
        })
        .collect();
    let mut moved: Vec<&Row> = rows.iter().filter(|r| r.year.is_some()).collect();
    moved.sort_by(|a, b| a.year.unwrap_or_default().total_cmp(&b.year.unwrap_or_default()));
    let mover = |r: &&Row| json!({"country": r.area.country, "currency": r.area.currency, "url": page_of(r.area), "y1": change(r.year)});
    let lines: Vec<(&str, &Series)> = HEADLINE
        .iter()
        .take(LINES)
        .filter_map(|(code, name)| Some((*name, data.get(&world::reer_metric(code))?)))
        .filter(|l| !l.1.is_empty())
        .collect();
    let (names, series): (Vec<&str>, Vec<&Series>) = lines.into_iter().unzip();
    json!({
        "month": month_text(latest),
        "since": rows.iter().map(|r| r.p.since).min().map(|d| d.format("%Y").to_string()),
        "count": rows.len(),
        "won": figures.iter().find(|f| f["code"] == "KR"),
        "yen": figures.iter().find(|f| f["code"] == "JP"),
        "figures": figures,
        "risen": moved.iter().rev().take(MOVERS).map(mover).collect::<Vec<_>>(),
        "fallen": moved.iter().take(MOVERS).map(mover).collect::<Vec<_>>(),
        "chart": month_chart(&names, &series),
        "table": table,
    })
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    // 25,000 rows that change once a month.
    static PAGE: crate::util::TtlCache<NaiveDate, Value> = crate::util::TtlCache::new(std::time::Duration::from_secs(600));
    let load = || async {
        let metrics: Vec<String> = AREAS.iter().map(|a| world::reer_metric(a.code)).collect();
        let names: Vec<&str> = metrics.iter().map(String::as_str).collect();
        Ok(ranking(&load_series(&app.db, &names, EVER).await?))
    };
    let data: Arc<Value> = PAGE.get_or_load(today_kst(), load).await?;
    render(app, &req, "real-exchange-rate.html", json!({"d": *data})).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// 132 months to 2026-11 that move from `from` to `to` in equal steps.
    fn monthly(from: f64, to: f64) -> Series {
        (0..132).map(|i| (d(2015 + (i + 11) / 12, (i + 11) as u32 % 12 + 1, 1), from + (to - from) * f64::from(i) / 131.0)).collect()
    }

    #[test]
    fn policy_gap_with_korea() {
        let korea: Series = vec![(d(2025, 12, 1), 2.5), (d(2026, 12, 24), 3.25)];
        let japan: Series = vec![(d(2025, 1, 24), 0.5), (d(2026, 12, 19), 1.5), (d(2026, 12, 21), 1.5)];
        let view = policy_view(world::area("JP").unwrap(), &japan, &korea, d(2026, 12, 26)).unwrap();
        assert_eq!((view["rate"].as_str(), view["date"].as_str()), (Some("1.50"), Some("2026-12-21")));
        assert_eq!((view["gap"].as_str(), view["year_ago"].as_str()), (Some("한국보다 1.75%p 낮음"), Some("한국보다 2.00%p 낮음")));
        assert_eq!(gap_text(1.0), "한국보다 1.00%p 높음");
        assert_eq!(gap_text(0.0), "한국과 같음");
        assert!(policy_view(world::area("JP").unwrap(), &vec![], &korea, d(2026, 12, 26)).is_none());
    }

    #[test]
    fn futures_side_and_change() {
        let view = futures_view(&vec![(d(2026, 12, 16), 4_824.0), (d(2026, 12, 21), 17_512.0)], false).unwrap();
        assert_eq!(
            (view["side"].as_str(), view["contracts"].as_str(), view["change"].as_str()),
            (Some("순매수"), Some("17,512"), Some("+12,688"))
        );
        assert!(view["position"].is_null(), "two reports are no history");
        let short = futures_view(&vec![(d(2026, 12, 21), -83_079.0)], false).unwrap();
        assert_eq!((short["side"].as_str(), short["contracts"].as_str()), (Some("순매도"), Some("83,079")));
        assert!(short["change"].is_null());
    }

    #[test]
    fn ranks_by_place_in_own_history() {
        let data = HashMap::from([
            ("reer_kr".to_string(), monthly(120.0, 95.0)),
            ("reer_jp".to_string(), monthly(100.0, 67.0)),
            ("reer_us".to_string(), monthly(90.0, 109.0)),
        ]);
        let view = ranking(&data);
        assert_eq!((view["count"].as_u64(), view["month"].as_str()), (Some(3), Some("2026년 11월")));
        let table = view["table"].as_array().unwrap();
        // Both at their lowest: the lower level comes first.
        assert_eq!(table.iter().map(|r| r["code"].as_str().unwrap()).collect::<Vec<_>>(), ["JP", "KR", "US"]);
        assert_eq!((table[2]["text"].as_str(), table[2]["level_rank"].as_u64()), (Some("상위 1%"), Some(3)));
        assert_eq!(view["won"]["order"], "가장 낮은 수준");
        assert_eq!(view["risen"][0]["country"], "미국");
        assert_eq!(view["fallen"][0]["country"], "일본");
        assert_eq!(table[1]["y1"]["dir"], "down");
        assert!(table[0]["y10"]["text"].as_str().is_some());
        assert_eq!(view["chart"]["start"], "2015.12");
        assert_eq!(view["chart"]["lines"].as_array().unwrap().len(), 3);
        assert!(ranking(&HashMap::new()).is_null());
    }
}
