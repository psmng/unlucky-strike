//! Korean lunar calendar (음력) for 1900-2050, server-side reader of the table
//! in `static/js/korean-lunar.js` (the converter itself runs in the browser).
//! Used for the per-year 음력 달력 pages and the holiday tables.
//!
//! The table comes from `scripts/lunar/lunar_table.py` and matches KASI
//! (한국천문연구원) data on every day from 1900-01-31 to 2050-12-31.

use std::sync::LazyLock;

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

const JS: &str = include_str!("../static/js/korean-lunar.js");

pub const FIRST_YEAR: i32 = 1900;
pub const LAST_YEAR: i32 = 2050;

struct YearData {
    start: NaiveDate,
    leap: u32,
    bits: u32,
}

static YEARS: LazyLock<Vec<YearData>> = LazyLock::new(|| {
    let start = JS.find("var DATA = \"").expect("DATA in korean-lunar.js") + "var DATA = \"".len();
    let end = start + JS[start..].find('"').expect("end of DATA");
    let data = &JS[start..end];
    assert_eq!(data.len(), ((LAST_YEAR - FIRST_YEAR + 1) * 8) as usize, "one 8-char entry per year");
    let epoch = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap();
    data.as_bytes()
        .chunks(8)
        .map(|c| {
            let c = std::str::from_utf8(c).unwrap();
            let num = |s: &str| u32::from_str_radix(s, 36).expect("base-36 digit");
            YearData { start: epoch + Duration::days(num(&c[..4]) as i64), leap: num(&c[4..5]), bits: num(&c[5..]) }
        })
        .collect()
});

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LunarDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub leap: bool,
}

impl LunarDate {
    /// "음력 11월 4일", "음력 윤6월 1일"
    pub fn text(&self) -> String {
        format!("{}{}월 {}일", if self.leap { "윤" } else { "" }, self.month, self.day)
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct LunarMonth {
    pub month: u32,
    pub leap: bool,
    /// 29 (작은달) or 30 (큰달)
    pub days: u32,
    pub start: NaiveDate,
}

impl LunarMonth {
    pub fn end(&self) -> NaiveDate {
        self.start + Duration::days(self.days as i64 - 1)
    }
}

/// Months of lunar year `year`, leap month in order.
pub fn months(year: i32) -> Option<Vec<LunarMonth>> {
    if !(FIRST_YEAR..=LAST_YEAR).contains(&year) {
        return None;
    }
    let y = &YEARS[(year - FIRST_YEAR) as usize];
    let count = if y.leap > 0 { 13 } else { 12 };
    let mut out = Vec::with_capacity(count);
    let (mut num, mut start) = (0, y.start);
    for i in 0..count {
        let leap = y.leap > 0 && i as u32 == y.leap;
        if !leap {
            num += 1;
        }
        let days = if y.bits >> i & 1 == 1 { 30 } else { 29 };
        out.push(LunarMonth { month: num, leap, days, start });
        start += Duration::days(days as i64);
    }
    Some(out)
}

/// Leap month number of a lunar year, if it has one.
pub fn leap_month(year: i32) -> Option<u32> {
    months(year)?.into_iter().find(|m| m.leap).map(|m| m.month)
}

pub fn to_lunar(date: NaiveDate) -> Option<LunarDate> {
    for year in [date.year(), date.year() - 1] {
        let Some(list) = months(year) else { continue };
        if date < list[0].start {
            continue;
        }
        return list.iter().find(|m| date <= m.end()).map(|m| LunarDate {
            year,
            month: m.month,
            day: (date - m.start).num_days() as u32 + 1,
            leap: m.leap,
        });
    }
    None
}

pub fn to_solar(l: LunarDate) -> Option<NaiveDate> {
    let m = months(l.year)?.into_iter().find(|m| m.month == l.month && m.leap == l.leap)?;
    (1..=m.days).contains(&l.day).then(|| m.start + Duration::days(l.day as i64 - 1))
}

/// Solar date a lunar date falls on in `year`, the way birthdays and 제사 are
/// kept: a leap month counts as the regular month, and day 30 becomes 29 in a
/// short month. Returns the date and whether it was moved.
pub fn anniversary(year: i32, month: u32, day: u32) -> Option<(NaiveDate, bool)> {
    let m = months(year)?.into_iter().find(|m| m.month == month && !m.leap)?;
    let d = day.min(m.days);
    Some((m.start + Duration::days(d as i64 - 1), d != day))
}

const STEMS: [&str; 10] = ["갑", "을", "병", "정", "무", "기", "경", "신", "임", "계"];
const BRANCHES: [&str; 12] = ["자", "축", "인", "묘", "진", "사", "오", "미", "신", "유", "술", "해"];
const STEMS_HANJA: [&str; 10] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
const BRANCHES_HANJA: [&str; 12] = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];

/// Place of a solar date in the 60 갑자 (0 = 갑자).
pub fn day_ganji_index(date: NaiveDate) -> usize {
    let n = (date - NaiveDate::from_ymd_opt(1900, 1, 1).unwrap()).num_days();
    (n + 10).rem_euclid(60) as usize // 1900-01-01 = 갑술
}

/// 일진 of a solar date: ("무오", "戊午") for 2000-01-01.
pub fn day_ganji(date: NaiveDate) -> (String, String) {
    let i = day_ganji_index(date);
    (format!("{}{}", STEMS[i % 10], BRANCHES[i % 12]), format!("{}{}", STEMS_HANJA[i % 10], BRANCHES_HANJA[i % 12]))
}

/// Lunar holidays and days people look up, by lunar month and day.
/// 섣달그믐 is the last day of month 12 and is handled separately.
pub const FESTIVALS: &[(&str, u32, u32, &str)] = &[
    ("설날", 1, 1, "음력 1월 1일, 앞뒤 하루씩 3일 공휴일"),
    ("정월대보름", 1, 15, "부럼 깨기, 오곡밥"),
    ("부처님오신날", 4, 8, "공휴일"),
    ("단오", 5, 5, "수릿날"),
    ("칠석", 7, 7, "견우와 직녀"),
    ("백중", 7, 15, "백종일"),
    ("추석", 8, 15, "한가위, 앞뒤 하루씩 3일 공휴일"),
];

#[derive(Serialize, Debug, Clone)]
pub struct Festival {
    pub name: &'static str,
    pub note: &'static str,
    pub lunar: String,
    pub date: NaiveDate,
}

/// Lunar holidays that fall in solar year `year`, in date order.
pub fn festivals(year: i32) -> Vec<Festival> {
    let mut out = Vec::new();
    for lunar_year in [year - 1, year] {
        let Some(list) = months(lunar_year) else { continue };
        for &(name, month, day, note) in FESTIVALS {
            if let Some(date) = to_solar(LunarDate { year: lunar_year, month, day, leap: false }) {
                out.push(Festival { name, note, lunar: format!("{month}월 {day}일"), date });
            }
        }
        // 섣달그믐: last day of the regular month 12.
        if let Some(m) = list.iter().rev().find(|m| m.month == 12 && !m.leap) {
            out.push(Festival {
                name: "섣달그믐",
                note: "한 해의 마지막 날, 설 연휴 첫날",
                lunar: format!("12월 {}일", m.days),
                date: m.end(),
            });
        }
    }
    out.retain(|f| f.date.year() == year);
    out.sort_by_key(|f| f.date);
    out
}

/// Years with a leap month: (year, leap month, its first and last solar day).
pub fn leap_years(from: i32, to: i32) -> Vec<(i32, LunarMonth)> {
    (from.max(FIRST_YEAR)..=to.min(LAST_YEAR)).filter_map(|y| months(y)?.into_iter().find(|m| m.leap).map(|m| (y, m))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn l(year: i32, month: u32, day: u32, leap: bool) -> LunarDate {
        LunarDate { year, month, day, leap }
    }

    #[test]
    fn matches_kasi_dates() {
        // From KASI data (korean-lunar-calendar package).
        let cases = [
            (d(1900, 1, 31), l(1900, 1, 1, false)),
            (d(1903, 10, 20), l(1903, 9, 1, false)),
            (d(1955, 6, 1), l(1955, 4, 11, false)),
            (d(1990, 5, 15), l(1990, 4, 21, false)),
            (d(2020, 5, 23), l(2020, 4, 1, true)),
            (d(2023, 3, 22), l(2023, 2, 1, true)),
            (d(2026, 12, 12), l(2026, 11, 4, false)),
            (d(2027, 2, 7), l(2027, 1, 1, false)),
            (d(2050, 12, 31), l(2050, 11, 18, false)),
        ];
        for (solar, lunar) in cases {
            assert_eq!(to_lunar(solar), Some(lunar), "{solar}");
            assert_eq!(to_solar(lunar), Some(solar), "{lunar:?}");
        }
        assert_eq!(to_lunar(d(1900, 1, 30)), None);
        assert_eq!(to_solar(l(2026, 1, 1, true)), None);
    }

    #[test]
    fn every_day_round_trips() {
        let mut day = d(1900, 1, 31);
        let mut last = to_lunar(day).unwrap();
        while day <= d(2050, 12, 31) {
            let lunar = to_lunar(day).unwrap();
            assert_eq!(to_solar(lunar), Some(day));
            assert!(lunar.day == last.day + 1 || lunar.day == 1, "{day}");
            last = lunar;
            day += Duration::days(1);
        }
    }

    #[test]
    fn leap_months_and_ganji() {
        assert_eq!(leap_month(2023), Some(2));
        assert_eq!(leap_month(2025), Some(6));
        assert_eq!(leap_month(2026), None);
        assert_eq!(leap_month(2028), Some(5));
        assert_eq!(day_ganji(d(2000, 1, 1)).0, "무오");
        assert_eq!(day_ganji(d(2026, 12, 12)).0, "경신");
    }

    #[test]
    fn festivals_match_the_holiday_table() {
        let f = festivals(2027);
        let date = |name: &str| f.iter().find(|x| x.name == name).unwrap().date;
        // 2027 공휴일 table in holidays.rs.
        assert_eq!(date("설날"), d(2027, 2, 7));
        assert_eq!(date("섣달그믐"), d(2027, 2, 6));
        assert_eq!(date("추석"), d(2027, 9, 15));
        assert_eq!(date("부처님오신날"), d(2027, 5, 13));
        for h in crate::holidays::table(2027).unwrap() {
            if h.name == "설날" || h.name == "추석" || h.name == "부처님오신날" {
                assert_eq!(f.iter().find(|x| x.name == h.name).unwrap().date, d(2027, h.month, h.day), "{}", h.name);
            }
        }
    }

    #[test]
    fn anniversary_moves_missing_days() {
        for year in 1900..=2050 {
            let (date, moved) = anniversary(year, 1, 30).unwrap();
            assert_eq!(to_lunar(date).unwrap().month, 1);
            assert_eq!(moved, to_lunar(date).unwrap().day == 29);
        }
    }
}
