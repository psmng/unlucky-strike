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
//!
//! What each event brought is collected by `jobs::econ_results` under the
//! event's `period`, and put in words by `econ_results`.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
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
/// 8 a.m. in Korea: month, day, the quarter covered, and whether it is the
/// second estimate (국민소득 잠정) instead of the first (속보).
const GDP: &[(u32, u32, (i32, u32), bool)] = &[
    (1, 21, (2026, 4), false),
    (3, 10, (2026, 4), true),
    (4, 22, (2027, 1), false),
    (6, 9, (2027, 1), true),
    (7, 22, (2027, 2), false),
    (9, 8, (2027, 2), true),
    (10, 26, (2027, 3), false),
    (12, 8, (2027, 3), true),
];

/// The last events of the year before, so that January has results to show.
/// GDP: 국민소득 잠정 of the third quarter.
const LAST_BOK: (i32, u32, u32) = (2026, 11, 26);
const LAST_FOMC: (i32, u32, u32) = (2026, 12, 9);
const LAST_GDP: (i32, u32, u32) = (2026, 12, 9);
const LAST_US: &[(Kind, (i32, u32, u32))] = &[(Kind::Cpi, (2026, 12, 10)), (Kind::Jobs, (2026, 12, 4)), (Kind::Pce, (2026, 12, 23))];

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
    /// What the event is about, unique within its kind and unchanged when
    /// its day moves: the decision day ("2027-01-14", for the FOMC the day in
    /// Washington), the month covered ("2026-12"), or the quarter and
    /// estimate ("2026Q4-1", "2026Q4-2").
    pub period: String,
}

impl Event {
    /// When the outcome is public. 금통위 has no fixed minute: it ends
    /// between 9:40 and 10:00 on most days.
    pub fn released_at(&self) -> DateTime<Utc> {
        let at = |date: NaiveDate, h: u32, m: u32, utc_offset: i64| {
            Utc.from_utc_datetime(&date.and_time(NaiveTime::from_hms_opt(h, m, 0).expect("valid time"))) - Duration::hours(utc_offset)
        };
        let eastern = |date: NaiveDate| if us_dst(date) { -4 } else { -5 };
        match self.kind {
            Kind::Bok => at(self.date, 10, 0, 9),
            Kind::Gdp => at(self.date, 8, 0, 9),
            Kind::Fomc => {
                let day = self.date - Duration::days(1);
                at(day, 14, 0, eastern(day))
            }
            Kind::Cpi | Kind::Jobs | Kind::Pce => at(self.date, 8, 30, eastern(self.date)),
        }
    }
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

/// First day of the month a monthly US report covers: the one before its
/// release. PCE comes out at the end of the next month, or in the first days
/// of the one after.
fn covered_month(kind: Kind, date: NaiveDate) -> NaiveDate {
    let slack = if kind == Kind::Pce { 10 } else { 0 };
    let first = (date - Duration::days(slack)).with_day(1).expect("first of a month");
    (first - Duration::days(1)).with_day(1).expect("first of a month")
}

/// A US report planned for `planned` and coming out on `date`.
fn us_release(kind: Kind, planned: NaiveDate, date: NaiveDate) -> Event {
    let covered = covered_month(kind, planned);
    let month = format!("{}월", covered.month());
    let title = match kind {
        Kind::Cpi => format!("미국 {month} 소비자물가(CPI)"),
        Kind::Jobs => format!("미국 {month} 고용보고서(실업률·비농업 고용)"),
        _ => format!("미국 {month} 개인소비지출(PCE) 물가"),
    };
    let period = covered.format("%Y-%m").to_string();
    Event { date, time: us_release_time(date), kind, title, local: None, projections: false, period }
}

fn bok(date: NaiveDate) -> Event {
    let title = "금통위 기준금리 결정".into();
    Event { date, time: "오전", kind: Kind::Bok, title, local: None, projections: false, period: date.to_string() }
}

/// `last`: the meeting's second day in Washington.
fn fomc(last: NaiveDate, projections: bool) -> Event {
    Event {
        date: last + Duration::days(1),
        time: if us_dst(last) { "새벽 3시" } else { "새벽 4시" },
        kind: Kind::Fomc,
        title: "FOMC 기준금리 결정".into(),
        local: Some(format!("현지 {}월 {}~{}일", last.month(), last.day() - 1, last.day())),
        projections,
        period: last.to_string(),
    }
}

fn gdp(date: NaiveDate, (year, quarter): (i32, u32), second: bool) -> Event {
    let annual = if quarter == 4 { "·연간" } else { "" };
    let what = if second { "국민소득 잠정" } else { "GDP 속보" };
    Event {
        date,
        time: "오전 8시",
        kind: Kind::Gdp,
        title: format!("한국 {year}년 {quarter}분기{annual} {what}"),
        local: None,
        projections: false,
        period: format!("{year}Q{quarter}-{}", if second { 2 } else { 1 }),
    }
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
    let ymd = |(y, m, d): (i32, u32, u32)| NaiveDate::from_ymd_opt(y, m, d).expect("valid calendar date");
    let mut out: Vec<Event> = vec![bok(ymd(LAST_BOK)), fomc(ymd(LAST_FOMC), true), gdp(ymd(LAST_GDP), (YEAR - 1, 3), true)];
    out.extend(BOK.iter().map(|(m, d)| bok(on(*m, *d))));
    out.extend(FOMC.iter().map(|(m, d, projections)| fomc(on(*m, *d), *projections)));
    out.extend(GDP.iter().map(|(m, d, quarter, second)| gdp(on(*m, *d), *quarter, *second)));
    for kind in [Kind::Cpi, Kind::Jobs, Kind::Pce] {
        let known = kind.release().and_then(|r| fred.get(r)).map(Vec::as_slice).unwrap_or_default();
        let last_year = LAST_US.iter().filter(|(k, _)| *k == kind).map(|(_, day)| ymd(*day));
        let table: Vec<NaiveDate> = last_year.chain(us_days(kind).iter().map(|(m, d)| on(*m, *d))).collect();
        for planned in &table {
            // FRED also lists revision days: one that has passed says nothing
            // about a release still ahead.
            let moved = known
                .iter()
                .filter(|f| (**f - *planned).num_days().abs() <= SAME_RELEASE_DAYS && (**f >= today || *planned < today))
                .min_by_key(|f| (**f - *planned).num_days().abs());
            out.push(us_release(kind, *planned, *moved.unwrap_or(planned)));
        }
        // Before and after the table, FRED is the only list.
        let (Some(first), Some(last)) = (table.first(), table.last()) else { continue };
        let margin = Duration::days(SAME_RELEASE_DAYS);
        out.extend(known.iter().filter(|f| **f < *first - margin || **f > *last + margin).map(|f| us_release(kind, *f, *f)));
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
        let last_year = |e: &&Event| e.date.year() < YEAR;
        assert_eq!(all.iter().filter(last_year).count(), 6, "one of each kind before January");
        let all: Vec<Event> = all.iter().filter(|e| !last_year(e)).cloned().collect();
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
        let first = &of(&all, Kind::Fomc)[1];
        assert_eq!(first.local.as_deref(), Some("현지 1월 26~27일"));
    }

    #[test]
    fn titles_name_the_month_covered() {
        let all = events(&HashMap::new(), d(2026, 12, 22));
        assert_eq!(of(&all, Kind::Cpi)[1].title, "미국 12월 소비자물가(CPI)");
        assert_eq!(of(&all, Kind::Jobs)[2].title, "미국 1월 고용보고서(실업률·비농업 고용)");
        let pce: Vec<&str> = of(&all, Kind::Pce).iter().map(|e| e.title.split(' ').nth(1).unwrap()).collect();
        assert_eq!(pce, ["11월", "12월", "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월"]);
        assert!(
            us_release(Kind::Pce, d(2027, 4, 1), d(2027, 4, 1)).title.contains(" 2월 "),
            "a PCE release that slips into the next month"
        );
    }

    #[test]
    fn fred_moves_and_adds_us_releases() {
        let fred: HashMap<String, Vec<NaiveDate>> =
            [("pce".to_string(), vec![d(2026, 12, 23), d(2027, 1, 29)]), ("cpi".to_string(), vec![d(2027, 1, 13)])].into();
        let all = events(&fred, d(2026, 12, 22));
        let pce: Vec<NaiveDate> = of(&all, Kind::Pce).iter().map(|e| e.date).collect();
        assert_eq!(pce[..3], [d(2026, 12, 23), d(2027, 1, 29), d(2027, 2, 25)], "known, moved, kept");
        assert_eq!(pce.len(), 13);
        assert_eq!(of(&all, Kind::Cpi).len(), 13, "the same day is not listed twice");
        let moved = of(&all, Kind::Pce)[1];
        assert_eq!((moved.period.as_str(), moved.title.contains(" 12월 ")), ("2026-12", true), "still the same report");

        // A revision day in FRED neither moves nor adds a release.
        let fred: HashMap<String, Vec<NaiveDate>> = [("cpi".to_string(), vec![d(2027, 1, 13), d(2027, 1, 26), d(2027, 2, 8)])].into();
        let cpi: Vec<NaiveDate> = of(&events(&fred, d(2027, 2, 9)), Kind::Cpi).iter().map(|e| e.date).collect();
        assert_eq!((cpi.len(), cpi[1], cpi[2]), (13, d(2027, 1, 13), d(2027, 2, 11)));
    }

    #[test]
    fn next_release_from_the_table() {
        assert_eq!(next_us_release("cpi", d(2026, 12, 11)), Some(d(2027, 1, 13)));
        assert_eq!(next_us_release("jobs", d(2027, 1, 9)), Some(d(2027, 2, 5)));
        assert_eq!(next_us_release("pce", d(2026, 12, 24)), Some(d(2027, 1, 28)));
        assert_eq!(next_us_release("cpi", d(2027, 12, 11)), None);
        assert_eq!(next_us_release("gdp", d(2027, 1, 1)), None);
    }

    #[test]
    fn periods_are_unique_within_a_kind() {
        let all = events(&HashMap::new(), d(2026, 12, 22));
        let mut keys: Vec<(Kind, &str)> = all.iter().map(|e| (e.kind, e.period.as_str())).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), all.len());
        assert!(all.iter().all(|e| e.period.len() <= 16), "fits the column");
        let period = |kind, date| all.iter().find(|e| e.kind == kind && e.date == date).unwrap().period.as_str();
        assert_eq!(period(Kind::Fomc, d(2027, 1, 28)), "2027-01-27");
        assert_eq!(period(Kind::Gdp, d(2027, 3, 10)), "2026Q4-2");
        assert_eq!(period(Kind::Jobs, d(2027, 1, 8)), "2026-12");
    }
}
