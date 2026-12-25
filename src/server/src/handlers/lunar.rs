//! 음력·양력 변환기 (/projects/lunar-converter/, the converter runs in the
//! browser from static/js/korean-lunar.js) and one 음력 달력 page per solar
//! year (/projects/lunar-converter/<year>/). No external data.

use chrono::{Datelike, Duration, NaiveDate};
use serde_json::json;

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::birth;
use crate::handlers::almanac;
use crate::lunar::{self, FIRST_YEAR, LAST_YEAR};
use crate::routes::reverse;
use crate::solar_terms;
use crate::util::today_kst;

/// Solar years with a 음력 달력 page (1900 starts on 1월 31일 in the lunar table).
pub fn page_years() -> std::ops::RangeInclusive<i32> {
    (FIRST_YEAR + 1)..=LAST_YEAR
}

/// Last content change of the year pages, for the sitemap: search engines
/// fetch them again when it moves.
pub const YEAR_PAGES_UPDATED: &str = "2026-12-25";

pub fn year_url(year: i32) -> String {
    reverse("lunar_converter_year", &[year.to_string()]).unwrap()
}

const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

pub fn date_text(d: NaiveDate) -> String {
    format!("{}년 {}월 {}일({})", d.year(), d.month(), d.day(), WEEKDAYS[d.weekday().num_days_from_monday() as usize])
}

pub fn short_text(d: NaiveDate) -> String {
    format!("{}월 {}일({})", d.month(), d.day(), WEEKDAYS[d.weekday().num_days_from_monday() as usize])
}

fn festival_rows(year: i32, today: NaiveDate) -> Vec<serde_json::Value> {
    lunar::festivals(year)
        .into_iter()
        .map(|f| {
            json!({
                "name": f.name,
                "note": f.note,
                "lunar": f.lunar,
                "date": f.date.to_string(),
                "text": short_text(f.date),
                "past": f.date < today,
                "in_days": (f.date - today).num_days(),
            })
        })
        .collect()
}

fn year_label(year: i32) -> serde_json::Value {
    let g = birth::ganji(year);
    let (_, hanja) = crate::saju::year_ganji(year);
    json!({"name": g.name, "hanja": hanja, "animal": g.animal, "label": g.label})
}

fn decades() -> Vec<serde_json::Value> {
    let years: Vec<i32> = page_years().collect();
    years
        .chunk_by(|a, b| a / 10 == b / 10)
        .rev()
        .map(|c| json!({"decade": c[0] / 10 * 10, "years": c.iter().map(|y| json!({"year": y, "url": year_url(*y)})).collect::<Vec<_>>()}))
        .collect()
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let this_year = today.year().clamp(FIRST_YEAR + 1, LAST_YEAR);
    // From October on, next year's holidays matter more.
    let fest_years: Vec<i32> = if today.month() >= 10 { vec![this_year, this_year + 1] } else { vec![this_year] };
    let fest_years: Vec<i32> = fest_years.into_iter().filter(|y| page_years().contains(y)).collect();
    let tables: Vec<_> = fest_years.iter().map(|&y| json!({"year": y, "url": year_url(y), "rows": festival_rows(y, today)})).collect();
    let leap_years: Vec<_> = lunar::leap_years(today.year() - 6, today.year() + 30)
        .into_iter()
        .map(|(y, m)| {
            json!({"year": y, "month": m.month, "days": m.days, "start": short_text(m.start), "end": short_text(m.end()), "url": year_url(y)})
        })
        .collect();
    let today_lunar = lunar::to_lunar(today);
    render(
        app,
        &req,
        "lunar-converter.html",
        json!({
            "today": today.to_string(),
            "today_text": date_text(today),
            "today_lunar": today_lunar.map(|l| json!({"year": l.year, "text": l.text(), "ganji": year_label(l.year)})),
            "today_day_ganji": lunar::day_ganji(today).0,
            "festival_tables": tables,
            "leap_years": leap_years,
            "decades": decades(),
            "first_year": FIRST_YEAR,
            "last_year": LAST_YEAR,
            "this_year": this_year,
        }),
    )
    .await
}

/// Years of the same 띠 around `year`, for "무슨 띠" lookups.
fn same_animal_years(year: i32, today: NaiveDate) -> Vec<serde_json::Value> {
    let from = (today.year() - 96).max(*page_years().start());
    let to = today.year() + 12;
    (from..=to)
        .filter(|y| (y - year).rem_euclid(12) == 0 && *y != year)
        .map(|y| json!({"year": y, "url": year_url(y), "ganji": birth::ganji(y).name}))
        .collect()
}

/// Age and 환갑·칠순·팔순 years of people born in `year`. None for years
/// where nobody alive or already born would ask.
fn born_in(year: i32, today: NaiveDate) -> Option<serde_json::Value> {
    let age = today.year() - year;
    (0..=100).contains(&age).then(|| {
        // 환갑 = 만 60세, 칠순·팔순 by the traditional count (born = 1).
        let milestones = [("환갑", 60), ("칠순", 69), ("팔순", 79)].map(|(name, n)| json!({"name": name, "year": year + n}));
        json!({
            "this_year": today.year(),
            "age": age,
            "next_year": today.year() + 1,
            "next_age": age + 1,
            "milestones": milestones,
        })
    })
}

/// Month grids of a solar year with the lunar date under each day.
fn calendar(year: i32) -> Vec<serde_json::Value> {
    let festivals = lunar::festivals(year);
    let terms = solar_terms::of_year(year);
    (1..=12)
        .map(|month| {
            let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
            let next =
                if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1) } else { NaiveDate::from_ymd_opt(year, month + 1, 1) }.unwrap();
            let mut cells: Vec<serde_json::Value> = vec![serde_json::Value::Null; first.weekday().num_days_from_sunday() as usize];
            let mut notes = Vec::new();
            let mut day = first;
            while day < next {
                let l = lunar::to_lunar(day);
                let fest = festivals.iter().find(|f| f.date == day);
                let term = terms.iter().find(|(_, at)| at.date() == day).map(|(info, _)| info.name);
                let mut cls = match day.weekday().num_days_from_sunday() {
                    0 => "off",
                    6 => "sat",
                    _ => "",
                }
                .to_string();
                if fest.is_some() {
                    cls.push_str(" fest");
                }
                if term.is_some() {
                    cls.push_str(" term");
                }
                let lunar_text = match l {
                    Some(l) if l.day == 1 => format!("{}{}.1", if l.leap { "윤" } else { "" }, l.month),
                    Some(l) => l.day.to_string(),
                    None => String::new(),
                };
                if let Some(l) = l.filter(|l| l.day == 1) {
                    notes.push(format!(
                        "{}일 음력 {}월 시작",
                        day.day(),
                        if l.leap { format!("윤{}", l.month) } else { l.month.to_string() }
                    ));
                }
                if let Some(f) = fest {
                    notes.push(format!("{}일 {}", day.day(), f.name));
                }
                if let Some(name) = term {
                    notes.push(format!("{}일 {name}", day.day()));
                }
                cells.push(json!({
                    "day": day.day(),
                    "lunar": lunar_text,
                    "first": l.is_some_and(|l| l.day == 1),
                    "cls": cls.trim(),
                    "title": l.map(|l| {
                        let names = fest.map(|f| f.name).into_iter().chain(term).fold(String::new(), |out, n| out + " " + n);
                        format!("음력 {}{names}", l.text())
                    }),
                }));
                day += Duration::days(1);
            }
            while cells.len() % 7 != 0 {
                cells.push(serde_json::Value::Null);
            }
            let weeks: Vec<Vec<serde_json::Value>> = cells.chunks(7).map(|w| w.to_vec()).collect();
            json!({"month": month, "weeks": weeks, "notes": notes})
        })
        .collect()
}

pub async fn year(app: &Shared, req: Req) -> HandlerResult {
    let year: i32 = req.route.param("year").parse().map_err(|_| AppError::NotFound)?;
    if !page_years().contains(&year) {
        return Err(AppError::NotFound);
    }
    let today = today_kst();
    let months = lunar::months(year).ok_or(AppError::NotFound)?;
    let new_year = months[0].start;
    let leap = months.iter().find(|m| m.leap);
    let total: u32 = months.iter().map(|m| m.days).sum();
    let month_rows: Vec<_> = months
        .iter()
        .map(|m| {
            json!({
                "name": if m.leap { format!("윤{}월", m.month) } else { format!("{}월", m.month) },
                "leap": m.leap,
                "days": m.days,
                "big": m.days == 30,
                "start": short_text(m.start),
                "start_year": m.start.year(),
                "end": short_text(m.end()),
                "end_year": m.end().year(),
            })
        })
        .collect();
    let chuseok = lunar::to_solar(lunar::LunarDate { year, month: 8, day: 15, leap: false });
    let link = |y: i32| page_years().contains(&y).then(|| json!({"year": y, "url": year_url(y)}));
    render(
        app,
        &req,
        "lunar-converter-year.html",
        json!({
            "year": year,
            "ganji": year_label(year),
            "new_year": date_text(new_year),
            "new_year_iso": new_year.to_string(),
            "chuseok": chuseok.map(date_text),
            "leap": leap.map(|m| json!({"month": m.month, "days": m.days, "start": date_text(m.start), "end": date_text(m.end())})),
            "total_days": total,
            "month_rows": month_rows,
            "festivals": festival_rows(year, today),
            "calendar": calendar(year),
            "prev": link(year - 1),
            "next": link(year + 1),
            "decades": decades(),
            // Years people are born in read as birthdays, later ones as a calendar to plan with.
            "is_past": year < today.year(),
            "ipchun": solar_terms::ipchun(year).map(|at| at.format("%-m월 %-d일 %H:%M").to_string()),
            "old_time": year <= 1961,
            "same_animal": same_animal_years(year, today),
            "born": born_in(year, today),
            "today": today.to_string(),
            "start_year": year,
            "first_year": FIRST_YEAR,
            "last_year": LAST_YEAR,
            "moving_url": almanac::YEARS.contains(&year).then(|| almanac::moving_url(year)),
            "terms_url": almanac::YEARS.contains(&year).then(|| almanac::terms_url(year)),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_has_every_day() {
        for y in [1901, 2027, 2050] {
            let cal = calendar(y);
            let days: usize = cal
                .iter()
                .map(|m| m["weeks"].as_array().unwrap().iter().flat_map(|w| w.as_array().unwrap()).filter(|c| !c.is_null()).count())
                .sum();
            assert_eq!(days, if y % 4 == 0 && y % 100 != 0 { 366 } else { 365 });
        }
        let feb = &calendar(2027)[1];
        assert!(feb["notes"].as_array().unwrap().iter().any(|n| n == "7일 설날"));
        assert!(feb["notes"].as_array().unwrap().iter().any(|n| n == "4일 입춘"));
        let marked: usize = calendar(2027).iter().map(|m| m["notes"].as_array().unwrap().len()).sum();
        assert_eq!(marked, 24 + 13 + lunar::festivals(2027).len(), "24절기, first days of 13 lunar months, holidays");
    }

    #[test]
    fn born_in_and_same_animal() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let b = born_in(1967, today).unwrap();
        assert_eq!((b["age"].as_i64(), b["next_age"].as_i64()), (Some(59), Some(60)));
        assert_eq!(b["milestones"][0]["year"], 2027);
        assert!(born_in(2027, today).is_none() && born_in(1901, today).is_none());
        let years: Vec<i64> = same_animal_years(2028, today).iter().map(|y| y["year"].as_i64().unwrap()).collect();
        assert_eq!(years, [1932, 1944, 1956, 1968, 1980, 1992, 2004, 2016]);
    }
}
