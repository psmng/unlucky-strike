//! 손 없는 날 (/projects/moving-days/) and 24절기·복날 (/projects/solar-terms/),
//! each with one page per year. Computed from the lunar and solar term tables,
//! no external data.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use serde_json::{Value, json};

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::handlers::lunar::{date_text, short_text, year_url as lunar_year_url};
use crate::lunar::{self, LunarDate};
use crate::routes::reverse;
use crate::solar_terms;
use crate::util::today_kst;
use crate::{ganji::ganji, holidays};

/// Years with their own pages. Kept short on purpose: these are looked up for
/// the current and coming years. Extend the end each year and never drop a
/// published year. The solar term times are checked up to 2029.
pub const YEARS: std::ops::RangeInclusive<i32> = 2026..=2029;

pub fn moving_url(year: i32) -> String {
    reverse("moving_days_year", &[year.to_string()]).unwrap()
}

pub fn terms_url(year: i32) -> String {
    reverse("solar_terms_year", &[year.to_string()]).unwrap()
}

fn year_param(req: &Req) -> Result<i32, AppError> {
    req.route.param("year").parse().ok().filter(|y| YEARS.contains(y)).ok_or(AppError::NotFound)
}

fn year_links(url: fn(i32) -> String) -> Vec<Value> {
    YEARS.map(|y| json!({"year": y, "url": url(y)})).collect()
}

/// `year`, when it has pages of its own.
fn neighbor(year: i32, url: fn(i32) -> String) -> Option<Value> {
    YEARS.contains(&year).then(|| json!({"year": year, "url": url(year)}))
}

// 손 없는 날 ---------------------------------------------------------------

/// 손 stays on earth on lunar days ending in 1 to 8 and is away on 9 and 0.
fn is_free(l: LunarDate) -> bool {
    matches!(l.day % 10, 9 | 0)
}

/// Where 손 is on a lunar day.
fn direction(l: LunarDate) -> &'static str {
    match l.day % 10 {
        1 | 2 => "동쪽",
        3 | 4 => "남쪽",
        5 | 6 => "서쪽",
        7 | 8 => "북쪽",
        _ => "없음",
    }
}

fn holiday_name(date: NaiveDate) -> Option<&'static str> {
    holidays::table(date.year())?.iter().find(|h| h.month == date.month() && h.day == date.day()).map(|h| h.name)
}

struct FreeDay {
    date: NaiveDate,
    lunar: LunarDate,
    holiday: Option<&'static str>,
}

impl FreeDay {
    fn weekend(&self) -> bool {
        self.date.weekday().num_days_from_monday() >= 5
    }

    /// No work that day: a weekend, or a public holiday where the table is known.
    fn day_off(&self) -> bool {
        self.weekend() || self.holiday.is_some()
    }

    fn json(&self, today: NaiveDate) -> Value {
        json!({
            "date": self.date.to_string(),
            "text": short_text(self.date),
            "lunar": self.lunar.text(),
            "off": self.day_off(),
            "weekend": self.weekend(),
            "holiday": self.holiday,
            "past": self.date < today,
            "in_days": (self.date - today).num_days(),
        })
    }
}

/// 손 없는 날 from `from` to `to`, both included.
fn free_days(from: NaiveDate, to: NaiveDate) -> Vec<FreeDay> {
    from.iter_days()
        .take_while(|d| *d <= to)
        .filter_map(|date| {
            let lunar = lunar::to_lunar(date).filter(|l| is_free(*l))?;
            Some(FreeDay { date, lunar, holiday: holiday_name(date) })
        })
        .collect()
}

fn month_bounds(year: i32, month: u32) -> (NaiveDate, NaiveDate) {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    (first, first + chrono::Months::new(1) - Duration::days(1))
}

/// "6일(수), 7일(목)"
fn day_list<'a>(days: impl Iterator<Item = &'a FreeDay>) -> String {
    days.map(|d| short_text(d.date).split_once(' ').unwrap().1.to_string()).collect::<Vec<_>>().join(", ")
}

/// One month: its 손 없는 날 and a calendar grid with them marked.
fn moving_month(year: i32, month: u32, today: NaiveDate) -> Value {
    let (first, last) = month_bounds(year, month);
    let days = free_days(first, last);
    let mut cells = vec![Value::Null; first.weekday().num_days_from_sunday() as usize];
    for date in first.iter_days().take_while(|d| *d <= last) {
        let l = lunar::to_lunar(date);
        let free = l.is_some_and(is_free);
        let red = date.weekday().num_days_from_sunday() == 0 || holiday_name(date).is_some();
        cells.push(json!({
            "day": date.day(),
            "lunar": l.map(|l| if l.day == 1 { format!("{}{}.1", if l.leap { "윤" } else { "" }, l.month) } else { l.day.to_string() }),
            "cls": format!("{}{}", if red { "off" } else if date.weekday().num_days_from_sunday() == 6 { "sat" } else { "" }, if free { " free" } else { "" }).trim(),
            "free": free,
        }));
    }
    cells.resize(cells.len().div_ceil(7) * 7, Value::Null);
    json!({
        "year": year,
        "month": month,
        "count": days.len(),
        "list": day_list(days.iter()),
        "off_list": day_list(days.iter().filter(|d| d.day_off())),
        "days": days.iter().map(|d| d.json(today)).collect::<Vec<_>>(),
        "weeks": cells.chunks(7).map(|w| w.to_vec()).collect::<Vec<_>>(),
    })
}

pub async fn moving_index(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let upcoming = free_days(today, today + Duration::days(120));
    let next_month = month_bounds(today.year(), today.month()).1 + Duration::days(1);
    render(
        app,
        &req,
        "moving-days.html",
        json!({
            "today_text": date_text(today),
            "today_lunar": lunar::to_lunar(today).map(|l| json!({"text": l.text(), "free": is_free(l), "direction": direction(l)})),
            "next": upcoming.iter().find(|d| d.date > today).map(|d| d.json(today)),
            "next_off": upcoming.iter().find(|d| d.date > today && d.day_off()).map(|d| d.json(today)),
            "off_days": upcoming.iter().filter(|d| d.day_off()).map(|d| d.json(today)).collect::<Vec<_>>(),
            "months": [moving_month(today.year(), today.month(), today), moving_month(next_month.year(), next_month.month(), today)],
            "years": year_links(moving_url),
            "terms_url": reverse("solar_terms", &[]),
        }),
    )
    .await
}

pub async fn moving_year(app: &Shared, req: Req) -> HandlerResult {
    let year = year_param(&req)?;
    let today = today_kst();
    let days = free_days(month_bounds(year, 1).0, month_bounds(year, 12).1);
    let months: Vec<Value> = (1..=12).map(|m| moving_month(year, m, today)).collect();
    render(
        app,
        &req,
        "moving-days-year.html",
        json!({
            "year": year,
            "total": days.len(),
            "off_total": days.iter().filter(|d| d.day_off()).count(),
            "has_holidays": holidays::table(year).is_some(),
            "months": months,
            "years": year_links(moving_url),
            "prev": neighbor(year - 1, moving_url),
            "next": neighbor(year + 1, moving_url),
            "lunar_url": lunar_year_url(year),
            "terms_url": terms_url(year),
        }),
    )
    .await
}

// 24절기 -------------------------------------------------------------------

fn time_text(at: NaiveDateTime) -> String {
    at.format("%H:%M").to_string()
}

fn term_rows(year: i32, today: NaiveDate) -> Vec<Value> {
    solar_terms::of_year(year)
        .into_iter()
        .map(|(info, at)| {
            json!({
                "name": info.name,
                "hanja": info.hanja,
                "season": info.season,
                "note": info.note,
                "year": year,
                "date": at.date().to_string(),
                "text": short_text(at.date()),
                "time": time_text(at),
                "lunar": lunar::to_lunar(at.date()).map(|l| l.text()),
                "past": at.date() < today,
                "in_days": (at.date() - today).num_days(),
            })
        })
        .collect()
}

/// 한식, 단오, 복날, 칠석 ... of a year in date order: days looked up with the 절기.
fn folk_days(year: i32, today: NaiveDate) -> Vec<Value> {
    let mut days: Vec<(&str, &str, NaiveDate)> = Vec::new();
    if let Some(b) = solar_terms::boknal(year) {
        days.push(("초복", "하지부터 세 번째 경일(庚日)", b.chobok));
        days.push(("중복", "하지부터 네 번째 경일", b.jungbok));
        days.push(("말복", "입추부터 첫 번째 경일", b.malbok));
    }
    if let Some(d) = solar_terms::hansik(year) {
        days.push(("한식", "동지에서 105일째 되는 날", d));
    }
    for f in lunar::festivals(year) {
        if matches!(f.name, "정월대보름" | "단오" | "칠석" | "백중") {
            days.push((f.name, f.note, f.date));
        }
    }
    days.sort_by_key(|d| d.2);
    days.into_iter()
        .map(|(name, note, d)| {
            json!({"name": name, "note": note, "year": year, "date": d.to_string(), "text": short_text(d), "past": d < today, "in_days": (d - today).num_days()})
        })
        .collect()
}

fn boknal_json(year: i32) -> Option<Value> {
    let b = solar_terms::boknal(year)?;
    Some(json!({
        "year": year,
        "chobok": short_text(b.chobok),
        "jungbok": short_text(b.jungbok),
        "malbok": short_text(b.malbok),
        // 중복 to 말복 is 10 days, or 20 when 입추 comes late (월복).
        "late": (b.malbok - b.jungbok).num_days() == 20,
    }))
}

pub async fn terms_index(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let year = today.year();
    let coming = |rows: Vec<Value>, n: usize| -> Vec<Value> { rows.into_iter().filter(|r| r["past"] == false).take(n).collect() };
    let both = |f: fn(i32, NaiveDate) -> Vec<Value>| [f(year, today), f(year + 1, today)].concat();
    // 복날 of this year until 말복 has passed, then of the next one.
    let bok_year = if solar_terms::boknal(year).is_some_and(|b| b.malbok >= today) { year } else { year + 1 };
    render(
        app,
        &req,
        "solar-terms.html",
        json!({
            "today_text": date_text(today),
            "upcoming": coming(both(term_rows), 8),
            "folk": coming(both(folk_days), 5),
            "boknal": boknal_json(bok_year),
            "terms": solar_terms::TERMS.iter().map(|t| json!({"name": t.name, "hanja": t.hanja, "season": t.season, "note": t.note})).collect::<Vec<_>>(),
            "years": year_links(terms_url),
        }),
    )
    .await
}

pub async fn terms_year(app: &Shared, req: Req) -> HandlerResult {
    let year = year_param(&req)?;
    let today = today_kst();
    let rows = term_rows(year, today);
    let row = |name: &str| rows.iter().find(|r| r["name"] == name).cloned();
    render(
        app,
        &req,
        "solar-terms-year.html",
        json!({
            "year": year,
            "ganji": ganji(year).name,
            "ipchun": row("입춘"),
            "haji": row("하지"),
            "ipchu": row("입추"),
            "dongji": row("동지"),
            // 동지 in the first ten days of lunar month 11 is 애동지.
            "dongji_kind": rows.last().and_then(|r| NaiveDate::parse_from_str(r["date"].as_str()?, "%Y-%m-%d").ok()).and_then(lunar::to_lunar).map(|l| match l.day {
                1..=10 => "애동지",
                11..=20 => "중동지",
                _ => "노동지",
            }),
            "terms": rows,
            "folk": folk_days(year, today),
            "boknal": boknal_json(year),
            "years": year_links(terms_url),
            "prev": neighbor(year - 1, terms_url),
            "next": neighbor(year + 1, terms_url),
            "lunar_url": lunar_year_url(year),
            "moving_url": moving_url(year),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn free_days_of_january_2027() {
        let (first, last) = month_bounds(2027, 1);
        let days = free_days(first, last);
        assert_eq!(day_list(days.iter()), "6일(수), 7일(목), 16일(토), 17일(일), 26일(화), 27일(수)");
        assert_eq!(day_list(days.iter().filter(|d| d.day_off())), "16일(토), 17일(일)");
        assert_eq!(days[0].lunar.text(), "11월 29일");
        // A public holiday on a weekday counts as a day off: 추석 연휴.
        let sept = free_days(d(2027, 9, 1), d(2027, 9, 30));
        assert!(sept.iter().filter(|d| d.holiday.is_some()).all(|d| d.day_off()));
    }

    #[test]
    fn direction_follows_the_lunar_day() {
        let l = |day| LunarDate { year: 2027, month: 1, day, leap: false };
        assert_eq!([1, 4, 15, 28].map(|n| direction(l(n))), ["동쪽", "남쪽", "서쪽", "북쪽"]);
        assert!([9, 10, 19, 20, 29, 30].iter().all(|&n| is_free(l(n)) && direction(l(n)) == "없음"));
        assert!((1..=30).filter(|&n| is_free(l(n))).count() == 6);
    }

    #[test]
    fn every_page_year_has_data() {
        for year in YEARS {
            assert_eq!(term_rows(year, d(2026, 12, 25)).len(), 24);
            assert_eq!(folk_days(year, d(2026, 12, 25)).len(), 8);
            for month in 1..=12 {
                let m = moving_month(year, month, d(2026, 12, 25));
                assert!((4..=7).contains(&m["count"].as_u64().unwrap()), "{year}-{month}");
            }
        }
    }
}
