//! 금융 일정: central bank decisions and economic releases of the year, from
//! each institution's published calendar, with Korean times.
//!
//! The dates are fixed tables, checked against the sources below on
//! 2026-12-22. US releases that FRED reports on another day than the table
//! (`projects_econ_release`, updated daily) follow FRED. Add the next year's
//! dates each December.
//!
//! - 금통위: 한국은행, 2027년 금융통화위원회 정기회의 일정 (2026-12)
//! - FOMC: federalreserve.gov/monetarypolicy/fomccalendars.htm (tentative)
//! - CPI, jobs: bls.gov/schedule/2027/home.htm
//! - PCE: bea.gov/news/schedule/next-year
//! - Korean GDP: 한국은행, 2027년중 통계 공표 일정 (2026-12-11)
//!
//! Korean CPI and jobs are left out: 국가데이터처 had not published its 2027
//! schedule when this was written.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::Serialize;

pub const YEAR: i32 = 2027;

/// A FRED date this close to a table date is the same release, moved.
const SAME_RELEASE_DAYS: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// 한국은행 금융통화위원회 통화정책방향 결정회의.
    Bok,
    Fomc,
    Cpi,
    Jobs,
    Pce,
    /// Korean GDP: 속보 and 잠정(국민소득).
    Gdp,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Bok, Kind::Fomc, Kind::Cpi, Kind::Jobs, Kind::Pce, Kind::Gdp];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Bok => "금통위",
            Kind::Fomc => "FOMC",
            Kind::Cpi => "미국 CPI",
            Kind::Jobs => "미국 고용",
            Kind::Pce => "미국 PCE",
            Kind::Gdp => "한국 GDP",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Bok => "bok",
            Kind::Fomc => "fomc",
            Kind::Cpi => "cpi",
            Kind::Jobs => "jobs",
            Kind::Pce => "pce",
            Kind::Gdp => "gdp",
        }
    }

    /// Release key in `projects_econ_release`, for reports FRED schedules.
    fn release(self) -> Option<&'static str> {
        matches!(self, Kind::Cpi | Kind::Jobs | Kind::Pce).then(|| self.key())
    }
}

type Days = [(u32, u32)];

/// Rate decisions (통화정책방향 결정회의).
const BOK: &Days = &[(1, 14), (2, 25), (4, 9), (5, 27), (7, 15), (8, 26), (10, 15), (11, 25)];
/// Second day of each regular meeting, when the statement comes out at 2 p.m.
/// Eastern, and whether economic projections (dot plot) come with it. The
/// October 26-27 meeting is a strategy meeting, not one of the seven.
const FOMC: &[(u32, u32, bool)] =
    &[(1, 27, false), (3, 17, true), (4, 28, false), (6, 9, true), (7, 28, false), (9, 15, true), (11, 17, true)];
/// 8:30 a.m. Eastern, covering the month before.
const CPI: &Days = &[(1, 13), (2, 11), (3, 10), (4, 13), (5, 12), (6, 10), (7, 14), (8, 11), (9, 14), (10, 14), (11, 10), (12, 10)];
const JOBS: &Days = &[(1, 8), (2, 5), (3, 5), (4, 2), (5, 7), (6, 4), (7, 2), (8, 6), (9, 3), (10, 8), (11, 5), (12, 3)];
const PCE: &Days = &[(1, 28), (2, 25), (3, 31), (4, 29), (5, 27), (6, 25), (7, 29), (8, 25), (9, 30), (10, 28), (11, 24), (12, 22)];
/// 8 a.m. in Korea: month, day, what.
const GDP: &[(u32, u32, &str)] = &[
    (1, 21, "2026년 4분기·연간 GDP 속보"),
    (3, 10, "2026년 4분기·연간 국민소득 잠정"),
    (4, 22, "2027년 1분기 GDP 속보"),
    (6, 9, "2027년 1분기 국민소득 잠정"),
    (7, 22, "2027년 2분기 GDP 속보"),
    (9, 8, "2027년 2분기 국민소득 잠정"),
    (10, 26, "2027년 3분기 GDP 속보"),
    (12, 8, "2027년 3분기 국민소득 잠정"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Day in Korea.
    pub date: NaiveDate,
    /// Korean time: "밤 10시 30분".
    pub time: &'static str,
    pub kind: Kind,
    pub title: String,
    /// Dates at the source when they differ from Korea's: "현지 1월 26~27일".
    pub local: Option<String>,
    /// FOMC with economic projections (dot plot).
    pub projections: bool,
}

/// Second Sunday of March to first Sunday of November: US daylight saving.
pub fn us_dst(date: NaiveDate) -> bool {
    let nth_sunday = |month: u32, n: u8| NaiveDate::from_weekday_of_month_opt(date.year(), month, Weekday::Sun, n);
    match (nth_sunday(3, 2), nth_sunday(11, 1)) {
        (Some(start), Some(end)) => date >= start && date < end,
        _ => false,
    }
}

pub fn weekday_ko(d: NaiveDate) -> &'static str {
    ["월", "화", "수", "목", "금", "토", "일"][d.weekday().num_days_from_monday() as usize]
}

/// "1월 14일(목)".
pub fn day_text(d: NaiveDate) -> String {
    format!("{}월 {}일({})", d.month(), d.day(), weekday_ko(d))
}

/// Korean time of an 8:30 a.m. Eastern release, on the same date.
pub fn us_release_time(date: NaiveDate) -> &'static str {
    if us_dst(date) { "밤 9시 30분" } else { "밤 10시 30분" }
}

fn on(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(YEAR, month, day).expect("valid calendar date")
}

/// Month a monthly US report covers: the one before its release. PCE comes
/// out at the end of the next month, or in the first days of the one after.
fn covered_month(kind: Kind, date: NaiveDate) -> String {
    let slack = if kind == Kind::Pce { 10 } else { 0 };
    let first = (date - Duration::days(slack)).with_day(1).expect("first of a month");
    format!("{}월", (first - Duration::days(1)).month())
}

fn us_release(kind: Kind, date: NaiveDate) -> Event {
    let month = covered_month(kind, date);
    let title = match kind {
        Kind::Cpi => format!("미국 {month} 소비자물가(CPI)"),
        Kind::Jobs => format!("미국 {month} 고용보고서(실업률·비농업 고용)"),
        _ => format!("미국 {month} 개인소비지출(PCE) 물가"),
    };
    Event { date, time: us_release_time(date), kind, title, local: None, projections: false }
}

fn us_days(kind: Kind) -> &'static Days {
    match kind {
        Kind::Cpi => CPI,
        Kind::Jobs => JOBS,
        Kind::Pce => PCE,
        _ => &[],
    }
}

/// Next date of a US report ("cpi", "jobs", "pce") in the table.
pub fn next_us_release(release: &str, today: NaiveDate) -> Option<NaiveDate> {
    let kind = Kind::ALL.into_iter().find(|k| k.release() == Some(release))?;
    us_days(kind).iter().map(|(m, d)| on(*m, *d)).find(|d| *d >= today)
}

/// Order of the time texts within a day.
fn time_order(time: &str) -> usize {
    ["새벽", "오전", "밤"].iter().position(|t| time.starts_with(t)).unwrap_or(usize::MAX)
}

/// Every event in order: the table, with US reports on FRED's days (`fred`:
/// release key -> dates), and FRED's own dates outside the table's year.
pub fn events(fred: &HashMap<String, Vec<NaiveDate>>, today: NaiveDate) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for (m, d) in BOK {
        out.push(Event {
            date: on(*m, *d),
            time: "오전",
            kind: Kind::Bok,
            title: "금통위 기준금리 결정".into(),
            local: None,
            projections: false,
        });
    }
    for (m, d, projections) in FOMC {
        let last = on(*m, *d);
        out.push(Event {
            date: last + Duration::days(1),
            time: if us_dst(last) { "새벽 3시" } else { "새벽 4시" },
            kind: Kind::Fomc,
            title: "FOMC 기준금리 결정".into(),
            local: Some(format!("현지 {}월 {}~{}일", m, d - 1, d)),
            projections: *projections,
        });
    }
    for (m, d, title) in GDP {
        out.push(Event {
            date: on(*m, *d),
            time: "오전 8시",
            kind: Kind::Gdp,
            title: format!("한국 {title}"),
            local: None,
            projections: false,
        });
    }
    for kind in [Kind::Cpi, Kind::Jobs, Kind::Pce] {
        let known = kind.release().and_then(|r| fred.get(r)).map(Vec::as_slice).unwrap_or_default();
        let table: Vec<NaiveDate> = us_days(kind).iter().map(|(m, d)| on(*m, *d)).collect();
        for planned in &table {
            // FRED also lists revision days: one that has passed says nothing
            // about a release still ahead.
            let moved = known
                .iter()
                .filter(|f| (**f - *planned).num_days().abs() <= SAME_RELEASE_DAYS && (**f >= today || *planned < today))
                .min_by_key(|f| (**f - *planned).num_days().abs());
            out.push(us_release(kind, *moved.unwrap_or(planned)));
        }
        // Before and after the table's year, FRED is the only list.
        let (Some(first), Some(last)) = (table.first(), table.last()) else { continue };
        let margin = Duration::days(SAME_RELEASE_DAYS);
        out.extend(known.iter().filter(|f| **f < *first - margin || **f > *last + margin).map(|f| us_release(kind, *f)));
    }
    out.sort_by_key(|e| (e.date, time_order(e.time), e.kind));
    out
}

/// Past year's and scheduled US release dates, as stored from FRED.
pub async fn fred_dates(db: &sqlx::PgPool) -> anyhow::Result<HashMap<String, Vec<NaiveDate>>> {
    let rows: Vec<(String, NaiveDate)> =
        sqlx::query_as("SELECT release, release_date FROM projects_econ_release ORDER BY release_date").fetch_all(db).await?;
    let mut out: HashMap<String, Vec<NaiveDate>> = HashMap::new();
    for (release, date) in rows {
        out.entry(release).or_default().push(date);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn of(events: &[Event], kind: Kind) -> Vec<&Event> {
        events.iter().filter(|e| e.kind == kind).collect()
    }

    #[test]
    fn full_year_from_the_tables() {
        let all = events(&HashMap::new(), d(2026, 12, 22));
        let counts: Vec<usize> = Kind::ALL.iter().map(|k| of(&all, *k).len()).collect();
        assert_eq!(counts, [8, 7, 12, 12, 12, 8]);
        assert!(all.windows(2).all(|w| w[0].date <= w[1].date), "in date order");
        let same_day: Vec<Kind> = all.iter().filter(|e| e.date == d(2027, 3, 10)).map(|e| e.kind).collect();
        assert_eq!(same_day, [Kind::Gdp, Kind::Cpi], "morning before night");
        // The weekdays the institutions print next to their dates.
        assert!(of(&all, Kind::Jobs).iter().all(|e| e.date.weekday() == Weekday::Fri));
        assert!(FOMC.iter().all(|(m, day, _)| on(*m, *day).weekday() == Weekday::Wed));
        assert!(all.iter().all(|e| !matches!(e.date.weekday(), Weekday::Sat | Weekday::Sun)), "no weekend events");
        // Korean events never fall on a public holiday.
        let holidays = crate::holidays::table(YEAR).unwrap();
        for e in all.iter().filter(|e| matches!(e.kind, Kind::Bok | Kind::Gdp)) {
            assert!(!holidays.iter().any(|h| (h.month, h.day) == (e.date.month(), e.date.day())), "{}", e.date);
        }
        assert_eq!(of(&all, Kind::Fomc).iter().filter(|e| e.projections).count(), 4);
    }

    #[test]
    fn korean_times_follow_us_daylight_saving() {
        // 2026: DST from 3/8 to 11/1.
        assert!(!us_dst(d(2026, 3, 7)) && us_dst(d(2026, 3, 8)) && us_dst(d(2026, 10, 31)) && !us_dst(d(2026, 11, 1)));
        let all = events(&HashMap::new(), d(2026, 12, 22));
        let at = |kind, date| all.iter().find(|e| e.kind == kind && e.date == date).unwrap_or_else(|| panic!("{date}")).time;
        // US daylight saving 2027: March 14 to November 7.
        assert_eq!(at(Kind::Fomc, d(2027, 1, 28)), "새벽 4시");
        assert_eq!(at(Kind::Fomc, d(2027, 3, 18)), "새벽 3시");
        assert_eq!(at(Kind::Fomc, d(2027, 11, 18)), "새벽 4시");
        assert_eq!(at(Kind::Cpi, d(2027, 3, 10)), "밤 10시 30분");
        assert_eq!(at(Kind::Cpi, d(2027, 4, 13)), "밤 9시 30분");
        assert_eq!(at(Kind::Jobs, d(2027, 11, 5)), "밤 9시 30분");
        assert_eq!(at(Kind::Cpi, d(2027, 11, 10)), "밤 10시 30분");
        let first = &of(&all, Kind::Fomc)[0];
        assert_eq!(first.local.as_deref(), Some("현지 1월 26~27일"));
    }

    #[test]
    fn titles_name_the_month_covered() {
        let all = events(&HashMap::new(), d(2026, 12, 22));
        assert_eq!(of(&all, Kind::Cpi)[0].title, "미국 12월 소비자물가(CPI)");
        assert_eq!(of(&all, Kind::Jobs)[1].title, "미국 1월 고용보고서(실업률·비농업 고용)");
        let pce: Vec<&str> = of(&all, Kind::Pce).iter().map(|e| e.title.split(' ').nth(1).unwrap()).collect();
        assert_eq!(pce, ["12월", "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월"]);
        assert!(us_release(Kind::Pce, d(2027, 4, 1)).title.contains(" 2월 "), "a PCE release that slips into the next month");
    }

    #[test]
    fn fred_moves_and_adds_us_releases() {
        let fred: HashMap<String, Vec<NaiveDate>> =
            [("pce".to_string(), vec![d(2026, 12, 23), d(2027, 1, 29)]), ("cpi".to_string(), vec![d(2027, 1, 13)])].into();
        let all = events(&fred, d(2026, 12, 22));
        let pce: Vec<NaiveDate> = of(&all, Kind::Pce).iter().map(|e| e.date).collect();
        assert_eq!(pce[..3], [d(2026, 12, 23), d(2027, 1, 29), d(2027, 2, 25)], "added, moved, kept");
        assert_eq!(pce.len(), 13);
        assert_eq!(of(&all, Kind::Cpi).len(), 12, "the same day is not listed twice");

        // A revision day in FRED neither moves nor adds a release.
        let fred: HashMap<String, Vec<NaiveDate>> = [("cpi".to_string(), vec![d(2027, 1, 13), d(2027, 1, 26), d(2027, 2, 8)])].into();
        let cpi: Vec<NaiveDate> = of(&events(&fred, d(2027, 2, 9)), Kind::Cpi).iter().map(|e| e.date).collect();
        assert_eq!((cpi.len(), cpi[0], cpi[1]), (12, d(2027, 1, 13), d(2027, 2, 11)));
    }

    #[test]
    fn next_release_from_the_table() {
        assert_eq!(next_us_release("cpi", d(2026, 12, 11)), Some(d(2027, 1, 13)));
        assert_eq!(next_us_release("jobs", d(2027, 1, 9)), Some(d(2027, 2, 5)));
        assert_eq!(next_us_release("pce", d(2026, 12, 24)), Some(d(2027, 1, 28)));
        assert_eq!(next_us_release("cpi", d(2027, 12, 11)), None);
        assert_eq!(next_us_release("gdp", d(2027, 1, 1)), None);
    }
}
