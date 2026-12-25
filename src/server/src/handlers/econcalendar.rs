//! /projects/finance-calendar/: 금통위, FOMC and economic release dates of
//! the year in Korean time, from `econ_calendar`, with what the past ones
//! brought (`econ_results`). The hub shows the next few and the latest ones.

use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::econ_calendar::{self, Event, Kind, YEAR, day_text};
use crate::econ_results::{self, Results};
use crate::routes::reverse;
use crate::util::today_kst;

/// A past event without an outcome is still being collected for this long;
/// after that the row just says it is over.
const COLLECTING_DAYS: i64 = 14;

/// "2027년 1월 14일(목)" when the year is not this year's.
fn full_day(date: NaiveDate, today: NaiveDate) -> String {
    if date.year() == today.year() { day_text(date) } else { format!("{}년 {}", date.year(), day_text(date)) }
}

fn view(e: &Event, today: NaiveDate, results: &Results) -> Value {
    let days = (e.date - today).num_days();
    let result = econ_results::of(results, e).map(|o| o.summary());
    json!({
        "date": e.date.to_string(),
        "day": day_text(e.date),
        "full": full_day(e.date, today),
        "time": e.time,
        "kind": e.kind,
        "label": e.kind.label(),
        "title": e.title,
        "local": e.local,
        "projections": e.projections,
        "days": days,
        "dday": match days {
            0 => "오늘".to_string(),
            1.. => format!("D-{days}"),
            _ => "지남".to_string(),
        },
        "past": days < 0,
        "waiting": result.is_none() && (-COLLECTING_DAYS..0).contains(&days),
        "result": result,
    })
}

/// The latest event of each kind with a known outcome, newest first.
fn latest_results(events: &[Event], today: NaiveDate, results: &Results) -> Vec<Value> {
    let mut latest: Vec<&Event> = Kind::ALL
        .into_iter()
        .filter_map(|kind| events.iter().rev().find(|e| e.kind == kind && econ_results::of(results, e).is_some()))
        .collect();
    latest.sort_by_key(|e| std::cmp::Reverse(e.released_at()));
    latest
        .into_iter()
        .map(|e| {
            let mut row = view(e, today, results);
            row["url"] = json!(econ_results::detail_route(e.kind).and_then(|name| reverse(name, &[])));
            row
        })
        .collect()
}

/// For the finance hub: the next `n` events, soonest first, and the latest
/// `m` outcomes, newest first.
pub async fn hub(db: &PgPool, today: NaiveDate, n: usize, m: usize) -> anyhow::Result<(Vec<Value>, Vec<Value>)> {
    let events = econ_calendar::events(&econ_calendar::listed_dates(db).await?, today);
    let results = econ_results::load(db).await?;
    let next = events.iter().filter(|e| e.date >= today && econ_results::of(&results, e).is_none());
    let next = next.take(n).map(|e| view(e, today, &results)).collect();
    let mut latest = latest_results(&events, today, &results);
    latest.truncate(m);
    Ok((next, latest))
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let events = econ_calendar::events(&econ_calendar::listed_dates(&app.db).await?, today);
    let results = econ_results::load(&app.db).await?;
    let view = |e: &Event| view(e, today, &results);
    // An event whose outcome is in has moved on to the results.
    let open = |e: &&Event| e.date >= today && econ_results::of(&results, e).is_none();
    let next: Vec<Value> = events.iter().filter(open).take(5).map(view).collect();
    let next_of = |kind: Kind| events.iter().filter(open).find(|e| e.kind == kind).map(view);
    // Grouped by the day in Korea, like the dates shown.
    let year: Vec<&Event> = events.iter().filter(|e| e.date.year() == YEAR).collect();
    let months: Vec<Value> = (1..=12)
        .map(|m| {
            let rows: Vec<Value> = year.iter().filter(|e| e.date.month() == m).map(|e| view(e)).collect();
            json!({"month": m, "rows": rows})
        })
        .collect();
    let of = |kind: Kind| -> Vec<Value> { year.iter().filter(|e| e.kind == kind).map(|e| view(e)).collect() };
    render(
        app,
        &req,
        "finance-calendar.html",
        json!({
            "year": YEAR,
            "today": today.to_string(),
            "next": next,
            "latest": latest_results(&events, today, &results),
            "next_bok": next_of(Kind::Bok),
            "next_fomc": next_of(Kind::Fomc),
            "months": months,
            "total": year.len(),
            "bok": of(Kind::Bok),
            "fomc": of(Kind::Fomc),
            "kinds": Kind::ALL.iter().map(|k| json!({"key": k.key(), "label": k.label(), "count": year.iter().filter(|e| e.kind == *k).count()})).collect::<Vec<_>>(),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::econ_results::Outcome;

    #[test]
    fn counts_the_days() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let events = econ_calendar::events(&std::collections::HashMap::new(), d(2026, 12, 29));
        let first_bok = events.iter().find(|e| e.kind == Kind::Bok && e.date.year() == YEAR).unwrap();
        let mut results = Results::new();
        let v = view(first_bok, d(2026, 12, 29), &results);
        assert_eq!((v["dday"].as_str(), v["full"].as_str(), v["past"].as_bool()), (Some("D-16"), Some("2027년 1월 14일(목)"), Some(false)));
        assert_eq!(view(first_bok, d(2027, 1, 14), &results)["dday"], "오늘");
        let past = view(first_bok, d(2027, 1, 15), &results);
        assert_eq!(
            (past["dday"].as_str(), past["full"].as_str(), past["past"].as_bool()),
            (Some("지남"), Some("1월 14일(목)"), Some(true))
        );
        assert_eq!((past["waiting"].as_bool(), past["result"].is_null()), (Some(true), true));
        assert_eq!(view(first_bok, d(2027, 1, 29), &results)["waiting"], false, "given up on");

        let key = |period: &str| ("bok".to_string(), period.to_string());
        results.insert(key("2027-01-14"), Outcome::Bok { rate: 3.25, prev: 3.25 });
        results.insert(key("2026-11-26"), Outcome::Bok { rate: 3.25, prev: 3.0 });
        let past = view(first_bok, d(2027, 1, 15), &results);
        assert_eq!((past["waiting"].as_bool(), past["result"]["note"].as_str()), (Some(false), Some("동결")));
        let latest = latest_results(&events, d(2027, 1, 15), &results);
        assert_eq!((latest.len(), latest[0]["date"].as_str()), (1, Some("2027-01-14")), "the newest of its kind");
    }
}
