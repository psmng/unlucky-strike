//! /projects/finance-calendar/: 금통위, FOMC and economic release dates of
//! the year in Korean time, from `econ_calendar`. The hub shows the next few.

use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::econ_calendar::{self, Event, Kind, YEAR, day_text};
use crate::util::today_kst;

/// "2027년 1월 14일(목)" when the year is not this year's.
fn full_day(date: NaiveDate, today: NaiveDate) -> String {
    if date.year() == today.year() { day_text(date) } else { format!("{}년 {}", date.year(), day_text(date)) }
}

fn view(e: &Event, today: NaiveDate) -> Value {
    let days = (e.date - today).num_days();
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
    })
}

/// The next `n` events, soonest first.
pub async fn upcoming(db: &PgPool, today: NaiveDate, n: usize) -> anyhow::Result<Vec<Value>> {
    let events = econ_calendar::events(&econ_calendar::fred_dates(db).await?, today);
    Ok(events.iter().filter(|e| e.date >= today).take(n).map(|e| view(e, today)).collect())
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let events = econ_calendar::events(&econ_calendar::fred_dates(&app.db).await?, today);
    let next: Vec<Value> = events.iter().filter(|e| e.date >= today).take(5).map(|e| view(e, today)).collect();
    let next_of = |kind: Kind| events.iter().find(|e| e.kind == kind && e.date >= today).map(|e| view(e, today));
    // Grouped by the day in Korea, like the dates shown.
    let year: Vec<&Event> = events.iter().filter(|e| e.date.year() == YEAR).collect();
    let months: Vec<Value> = (1..=12)
        .map(|m| {
            let rows: Vec<Value> = year.iter().filter(|e| e.date.month() == m).map(|e| view(e, today)).collect();
            json!({"month": m, "rows": rows})
        })
        .collect();
    let of = |kind: Kind| -> Vec<Value> { year.iter().filter(|e| e.kind == kind).map(|e| view(e, today)).collect() };
    render(
        app,
        &req,
        "finance-calendar.html",
        json!({
            "year": YEAR,
            "today": today.to_string(),
            "next": next,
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

    #[test]
    fn counts_the_days() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let events = econ_calendar::events(&std::collections::HashMap::new(), d(2026, 12, 29));
        let first_bok = events.iter().find(|e| e.kind == Kind::Bok).unwrap();
        let v = view(first_bok, d(2026, 12, 29));
        assert_eq!((v["dday"].as_str(), v["full"].as_str(), v["past"].as_bool()), (Some("D-16"), Some("2027년 1월 14일(목)"), Some(false)));
        assert_eq!(view(first_bok, d(2027, 1, 14))["dday"], "오늘");
        let past = view(first_bok, d(2027, 1, 15));
        assert_eq!(
            (past["dday"].as_str(), past["full"].as_str(), past["past"].as_bool()),
            (Some("지남"), Some("1월 14일(목)"), Some(true))
        );
    }
}
