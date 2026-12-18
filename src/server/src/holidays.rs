//! 공휴일·연휴 달력: fixed holiday table per year (한국천문연구원 월력요항),
//! long weekends and "연차 꿀팁" (which leave days make the longest breaks),
//! all computed from the table without external data.

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::Serialize;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// 국경일 (3·1절, 제헌절, 광복절, 개천절, 한글날).
    National,
    /// Other 관공서 공휴일.
    Public,
    /// 대체공휴일.
    Substitute,
}

pub struct Holiday {
    pub month: u32,
    pub day: u32,
    pub name: &'static str,
    pub kind: Kind,
}

const fn h(month: u32, day: u32, name: &'static str, kind: Kind) -> Holiday {
    Holiday { month, day, name, kind }
}

use Kind::{National as N, Public as P, Substitute as S};

/// 2027 from the 월력요항 (우주항공청, published 2026-06-29; checked
/// against 한국천문연구원 천문우주정보 2026-12-18).
static Y2027: &[Holiday] = &[
    h(1, 1, "신정(1월 1일)", P),
    h(2, 6, "설날 연휴", P),
    h(2, 7, "설날", P),
    h(2, 8, "설날 연휴", P),
    h(2, 9, "대체공휴일(설날)", S),
    h(3, 1, "3·1절", N),
    h(5, 1, "노동절", P),
    h(5, 3, "대체공휴일(노동절)", S),
    h(5, 5, "어린이날", P),
    h(5, 13, "부처님오신날", P),
    h(6, 6, "현충일", P),
    h(7, 17, "제헌절", N),
    h(7, 19, "대체공휴일(제헌절)", S),
    h(8, 15, "광복절", N),
    h(8, 16, "대체공휴일(광복절)", S),
    h(9, 14, "추석 연휴", P),
    h(9, 15, "추석", P),
    h(9, 16, "추석 연휴", P),
    h(10, 3, "개천절", N),
    h(10, 4, "대체공휴일(개천절)", S),
    h(10, 9, "한글날", N),
    h(10, 11, "대체공휴일(한글날)", S),
    h(12, 25, "기독탄신일(성탄절)", P),
    h(12, 27, "대체공휴일(성탄절)", S),
];

/// The year the page shows: next year from December, else this year.
pub fn featured_year(today: NaiveDate) -> i32 {
    if today.month() == 12 && table(today.year() + 1).is_some() { today.year() + 1 } else { today.year() }
}

pub fn table(year: i32) -> Option<&'static [Holiday]> {
    match year {
        2027 => Some(Y2027),
        _ => None,
    }
}

/// Years with a table, for the year links.
pub const YEARS: &[i32] = &[2027];

fn date(year: i32, x: &Holiday) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, x.month, x.day).expect("valid holiday date")
}

fn weekday_ko(d: NaiveDate) -> &'static str {
    ["월", "화", "수", "목", "금", "토", "일"][d.weekday().num_days_from_monday() as usize]
}

fn md(d: NaiveDate) -> String {
    format!("{}월 {}일({})", d.month(), d.day(), weekday_ko(d))
}

fn span_text(a: NaiveDate, b: NaiveDate) -> String {
    if a == b {
        md(a)
    } else if a.month() == b.month() && a.year() == b.year() {
        format!("{}월 {}일({})~{}일({})", a.month(), a.day(), weekday_ko(a), b.day(), weekday_ko(b))
    } else if a.year() == b.year() {
        format!("{}~{}", md(a), md(b))
    } else {
        format!("{}~{}년 {}", md(a), b.year(), md(b))
    }
}

fn is_weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

#[derive(Serialize)]
pub struct Row {
    pub date: String,
    pub text: String,
    pub weekday: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub weekend: bool,
    pub past: bool,
}

#[derive(Serialize)]
pub struct Break {
    pub text: String,
    pub days: i64,
    pub names: Vec<&'static str>,
}

#[derive(Serialize)]
pub struct Tip {
    #[serde(skip)]
    span: (NaiveDate, NaiveDate),
    pub leave_text: String,
    pub leave_days: i64,
    pub break_text: String,
    pub days: i64,
    pub names: Vec<&'static str>,
}

#[derive(Serialize)]
pub struct Cell {
    pub day: u32,
    pub cls: &'static str,
    pub title: &'static str,
}

#[derive(Serialize)]
pub struct Month {
    pub month: u32,
    /// Weeks from Sunday; `None` pads days outside the month.
    pub weeks: Vec<Vec<Option<Cell>>>,
    pub holidays: Vec<String>,
    /// Holidays on Monday to Friday (days a weekday worker gets off).
    pub weekday_off: usize,
    /// Monday to Friday days that are not holidays (근무일수).
    pub workdays: usize,
}

/// A main holiday break (설날, 추석) for the summary lines.
#[derive(Serialize)]
pub struct Season {
    pub text: String,
    pub days: i64,
}

#[derive(Serialize)]
pub struct Report {
    pub year: i32,
    pub ganji: &'static str,
    pub rows: Vec<Row>,
    /// Holidays that are not on a weekend (actual days off on weekdays).
    pub weekday_holidays: usize,
    pub substitutes: usize,
    /// Weekends plus weekday holidays, for a Monday-to-Friday worker.
    pub days_off: usize,
    /// Monday to Friday days that are not holidays, for the whole year.
    pub workdays: usize,
    pub seol: Option<Season>,
    pub chuseok: Option<Season>,
    pub breaks: Vec<Break>,
    pub tips: Vec<Tip>,
    pub months: Vec<Month>,
    pub next: Option<Row>,
    pub next_in: Option<i64>,
}

/// 60갑자 name and animal of a year, e.g. 2027 → "정미년(丁未年) 붉은 양띠".
pub fn ganji(year: i32) -> &'static str {
    match year {
        2026 => "병오년(丙午年) 붉은 말띠",
        2027 => "정미년(丁未年) 붉은 양띠",
        2028 => "무신년(戊申年) 누런 원숭이띠",
        _ => "",
    }
}

pub fn report(year: i32, today: NaiveDate) -> Option<Report> {
    let list = table(year)?;
    let holiday_on = |d: NaiveDate| list.iter().find(|x| date(year, x) == d);
    let off = |d: NaiveDate| is_weekend(d) || (d.year() == year && holiday_on(d).is_some());

    let row = |x: &Holiday| {
        let d = date(year, x);
        Row {
            date: d.to_string(),
            text: md(d),
            weekday: weekday_ko(d),
            name: x.name,
            kind: x.kind,
            weekend: is_weekend(d),
            past: d < today,
        }
    };
    let rows: Vec<Row> = list.iter().map(row).collect();
    let weekday_holidays = list.iter().filter(|x| !is_weekend(date(year, x))).count();
    let substitutes = list.iter().filter(|x| x.kind == Kind::Substitute).count();
    let first = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
    let last = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
    let all: Vec<NaiveDate> = first.iter_days().take_while(|d| *d <= last).collect();
    let days_off = all.iter().filter(|d| off(**d)).count();

    // Runs of consecutive days off (weekends included) that hold a holiday.
    // Extend a few days into the next year so a year-end break is complete.
    let scan_end = last + Duration::days(7);
    let days: Vec<NaiveDate> = first.iter_days().take_while(|d| *d <= scan_end).collect();
    let mut runs: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for d in &days {
        if off(*d) {
            match runs.last_mut() {
                Some((_, end)) if *end + Duration::days(1) == *d => *end = *d,
                _ => runs.push((*d, *d)),
            }
        }
    }
    let names_in = |a: NaiveDate, b: NaiveDate| -> Vec<&'static str> {
        let mut v: Vec<&'static str> = Vec::new();
        for x in list {
            let d = date(year, x);
            if d >= a && d <= b && x.kind != Kind::Substitute {
                let base = x.name.trim_end_matches(" 연휴");
                if !v.contains(&base) {
                    v.push(base);
                }
            }
        }
        v
    };
    let breaks: Vec<Break> = runs
        .iter()
        .filter(|(a, b)| (*b - *a).num_days() >= 2 && !names_in(*a, *b).is_empty())
        .map(|(a, b)| Break { text: span_text(*a, *b), days: (*b - *a).num_days() + 1, names: names_in(*a, *b) })
        .collect();

    // 연차 꿀팁: bridge consecutive runs with up to 4 leave days. Keep, per
    // holiday cluster, the options where each extra leave day buys more rest.
    let mut tips: Vec<Tip> = Vec::new();
    let holiday_runs: Vec<usize> = (0..runs.len()).filter(|&i| !names_in(runs[i].0, runs[i].1).is_empty()).collect();
    let mut used: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for &i in &holiday_runs {
        let mut best: Vec<(i64, usize, usize)> = Vec::new(); // (leave, from run, to run)
        for from in i.saturating_sub(2)..=i {
            for to in i..(i + 3).min(runs.len()) {
                let leave: i64 = (from..to).map(|k| (runs[k + 1].0 - runs[k].1).num_days() - 1).sum();
                if (1..=4).contains(&leave) {
                    best.push((leave, from, to));
                }
            }
        }
        let mut options: Vec<Tip> = Vec::new();
        let mut best_days = (runs[i].1 - runs[i].0).num_days() + 1;
        best.sort_by_key(|(leave, from, to)| (*leave, -((runs[*to].1 - runs[*from].0).num_days())));
        for (leave, from, to) in best {
            let (a, b) = (runs[from].0, runs[to].1);
            let total = (b - a).num_days() + 1;
            // Worth it: more than two days of rest per leave day.
            if total <= best_days || total < leave * 2 + 1 || used.contains(&(a, b)) || a.year() != year {
                continue;
            }
            let runs = &runs;
            let leave_days: Vec<NaiveDate> =
                (from..to).flat_map(|k| runs[k].1.succ_opt().unwrap().iter_days().take_while(move |d| *d < runs[k + 1].0)).collect();
            let leave_text = group_dates(&leave_days);
            used.push((a, b));
            best_days = total;
            options.push(Tip {
                span: (a, b),
                leave_text,
                leave_days: leave,
                break_text: span_text(a, b),
                days: total,
                names: names_in(a, b),
            });
        }
        tips.extend(options.into_iter().take(2));
    }
    // Drop a tip when an overlapping one gives as much rest for less leave.
    let dominated = |t: &Tip| {
        tips.iter().any(|u| {
            u.span.0 <= t.span.1
                && t.span.0 <= u.span.1
                && u.leave_days <= t.leave_days
                && u.days >= t.days
                && (u.leave_days < t.leave_days || u.days > t.days)
        })
    };
    let keep: Vec<bool> = tips.iter().map(|t| !dominated(t)).collect();
    let mut keep = keep.into_iter();
    tips.retain(|_| keep.next().unwrap());
    tips.sort_by_key(|t| t.span.0);

    let months = (1..=12).map(|m| month_grid(year, m, list)).collect();
    let workdays = all.len() - days_off;
    let season = |name: &str| breaks.iter().find(|b| b.names.contains(&name)).map(|b| Season { text: b.text.clone(), days: b.days });
    let (seol, chuseok) = (season("설날"), season("추석"));
    let next = list.iter().find(|x| date(year, x) >= today).map(row);
    let next_in = list.iter().map(|x| date(year, x)).find(|d| *d >= today).map(|d| (d - today).num_days());

    Some(Report {
        year,
        ganji: ganji(year),
        rows,
        weekday_holidays,
        substitutes,
        days_off,
        workdays,
        seol,
        chuseok,
        breaks,
        tips,
        months,
        next,
        next_in,
    })
}

/// "2월 10일(수)~12일(금)" style text for leave days, grouping consecutive days.
fn group_dates(days: &[NaiveDate]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < days.len() {
        let mut j = i;
        while j + 1 < days.len() && days[j + 1] == days[j] + Duration::days(1) {
            j += 1;
        }
        parts.push(span_text(days[i], days[j]));
        i = j + 1;
    }
    parts.join(", ")
}

fn month_grid(year: i32, month: u32, list: &[Holiday]) -> Month {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    let mut weeks: Vec<Vec<Option<Cell>>> = Vec::new();
    let mut week: Vec<Option<Cell>> = (0..first.weekday().num_days_from_sunday()).map(|_| None).collect();
    let mut holidays = Vec::new();
    let (mut weekday_off, mut workdays) = (0, 0);
    for d in first.iter_days().take_while(|d| d.month() == month) {
        let hol = list.iter().find(|x| x.month == month && x.day == d.day());
        let cls = match (hol, d.weekday()) {
            (Some(_), _) | (None, Weekday::Sun) => "off",
            (None, Weekday::Sat) => "sat",
            _ => "",
        };
        if !is_weekend(d) {
            if hol.is_some() {
                weekday_off += 1;
            } else {
                workdays += 1;
            }
        }
        if let Some(x) = hol {
            holidays.push(format!("{}일 {}", d.day(), x.name));
        }
        week.push(Some(Cell { day: d.day(), cls, title: hol.map(|x| x.name).unwrap_or("") }));
        if week.len() == 7 {
            weeks.push(std::mem::take(&mut week));
        }
    }
    if !week.is_empty() {
        while week.len() < 7 {
            week.push(None);
        }
        weeks.push(week);
    }
    Month { month, weeks, holidays, weekday_off, workdays }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    #[test]
    fn table_2027_matches_official_counts() {
        let r = report(2027, d(2026, 12, 6)).unwrap();
        assert_eq!(r.rows.len(), 24);
        assert_eq!(r.substitutes, 7);
        // 월력요항 기사: 주 5일제 기준 쉬는 날 119일, 3일 이상 연휴 10번(추석 포함, 5월 3일 연휴 포함).
        assert_eq!(r.days_off, 119);
        assert_eq!(r.breaks.len(), 10, "{:?}", r.breaks.iter().map(|b| &b.text).collect::<Vec<_>>());
        assert_eq!(r.breaks[1].text, "2월 6일(토)~9일(화)");
        assert_eq!(r.breaks[1].days, 4);
        assert_eq!(r.next_in, Some(26));
        assert_eq!(r.workdays, 365 - 119);
        assert_eq!(r.months.iter().map(|m| m.workdays).sum::<usize>(), r.workdays);
        // 2월: 설 연휴 8·9일, 평일 20일 중 근무일 18일. 5월: 3·5·13일 쉬고 18일.
        assert_eq!((r.months[1].weekday_off, r.months[1].workdays), (2, 18));
        assert_eq!((r.months[4].weekday_off, r.months[4].workdays), (3, 18));
        assert_eq!(r.seol.as_ref().map(|s| (s.text.as_str(), s.days)), Some(("2월 6일(토)~9일(화)", 4)));
        assert_eq!(r.chuseok.as_ref().map(|s| (s.text.as_str(), s.days)), Some(("9월 14일(화)~16일(목)", 3)));
        assert_eq!(featured_year(d(2026, 12, 6)), 2027);
        assert_eq!(featured_year(d(2027, 3, 1)), 2027);
    }

    #[test]
    fn leave_tips_bridge_holidays() {
        let r = report(2027, d(2026, 12, 6)).unwrap();
        let find = |s: &str| r.tips.iter().find(|t| t.leave_text == s);
        let seol = find("2월 10일(수)~12일(금)").expect("설 연차 3일");
        assert_eq!((seol.days, seol.break_text.as_str()), (9, "2월 6일(토)~14일(일)"));
        let hangul = find("10월 5일(화)~8일(금)").expect("개천절~한글날 연차 4일");
        assert_eq!(hangul.days, 10);
        let may = find("5월 4일(화)").expect("어린이날 연차 1일");
        assert_eq!(may.days, 5);
        let xmas = find("12월 28일(화)~31일(금)").expect("연말 연차 4일");
        assert_eq!(xmas.break_text, "12월 25일(토)~2028년 1월 2일(일)");
        assert!(r.tips.iter().all(|t| t.leave_days <= 4 && t.days >= t.leave_days * 2 + 1));
    }

    #[test]
    fn month_grid_starts_on_sunday() {
        let r = report(2027, d(2027, 1, 1)).unwrap();
        let jan = &r.months[0];
        // 2027-01-01 is a Friday: five empty cells first.
        assert!(jan.weeks[0][..5].iter().all(|c| c.is_none()));
        assert_eq!(jan.weeks[0][5].as_ref().unwrap().cls, "off");
        assert_eq!(jan.weeks[0][6].as_ref().unwrap().cls, "sat");
    }
}
