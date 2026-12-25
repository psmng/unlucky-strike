//! 24절기 for 1901-2050 and the days counted from them (복날, 한식).
//!
//! The times come from `scripts/lunar/solar_terms_24.py` (JPL ephemeris) and
//! match 한국천문연구원 to the minute (see the tests).

use std::sync::LazyLock;

use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde::Serialize;

use crate::lunar;

const DATA: &str = include_str!("solar_terms.txt");

pub const FIRST_YEAR: i32 = 1901;
pub const LAST_YEAR: i32 = 2050;

pub struct TermInfo {
    pub name: &'static str,
    pub hanja: &'static str,
    pub season: &'static str,
    pub note: &'static str,
}

const fn t(name: &'static str, hanja: &'static str, season: &'static str, note: &'static str) -> TermInfo {
    TermInfo { name, hanja, season, note }
}

/// In calendar order, 소한 (early January) to 동지 (late December).
pub static TERMS: [TermInfo; 24] = [
    t("소한", "小寒", "겨울", "작은 추위라는 뜻이지만 한국에서는 한 해 가운데 가장 추운 무렵"),
    t("대한", "大寒", "겨울", "큰 추위, 겨울의 마지막 절기"),
    t("입춘", "立春", "봄", "봄의 시작, 대문에 입춘대길을 써 붙이는 날"),
    t("우수", "雨水", "봄", "눈이 녹아 비가 되는 때"),
    t("경칩", "驚蟄", "봄", "겨울잠 자던 동물이 깨어나는 때"),
    t("춘분", "春分", "봄", "낮과 밤의 길이가 거의 같은 봄날"),
    t("청명", "淸明", "봄", "하늘이 맑아지고 봄 농사를 준비하는 때"),
    t("곡우", "穀雨", "봄", "봄비가 내려 곡식을 기름지게 하는 때"),
    t("입하", "立夏", "여름", "여름의 시작"),
    t("소만", "小滿", "여름", "햇볕이 넉넉해 만물이 자라 차오르는 때"),
    t("망종", "芒種", "여름", "보리를 거두고 모를 심는 때"),
    t("하지", "夏至", "여름", "한 해 가운데 낮이 가장 긴 날"),
    t("소서", "小暑", "여름", "작은 더위, 본격적인 더위의 시작"),
    t("대서", "大暑", "여름", "큰 더위, 한 해 가운데 가장 더운 무렵"),
    t("입추", "立秋", "가을", "가을의 시작"),
    t("처서", "處暑", "가을", "더위가 물러가는 때"),
    t("백로", "白露", "가을", "풀잎에 흰 이슬이 맺히는 때"),
    t("추분", "秋分", "가을", "낮과 밤의 길이가 거의 같은 가을날"),
    t("한로", "寒露", "가을", "찬 이슬이 맺히는 때"),
    t("상강", "霜降", "가을", "서리가 내리는 때"),
    t("입동", "立冬", "겨울", "겨울의 시작, 김장을 준비하는 때"),
    t("소설", "小雪", "겨울", "첫눈이 내리는 무렵"),
    t("대설", "大雪", "겨울", "눈이 많이 내리는 때"),
    t("동지", "冬至", "겨울", "한 해 가운데 밤이 가장 긴 날, 팥죽을 먹는 날"),
];

const IPCHUN: usize = 2;
const HAJI: usize = 11;
const IPCHU: usize = 14;
const DONGJI: usize = 23;

static YEARS: LazyLock<Vec<[u32; 24]>> = LazyLock::new(|| {
    DATA.lines().map(|line| std::array::from_fn(|i| u32::from_str_radix(&line[i * 4..i * 4 + 4], 36).expect("base-36 minutes"))).collect()
});

/// When term `index` of `TERMS` falls in `year`, in the Korean standard time
/// of that year (KST since August 1961).
fn at(year: i32, index: usize) -> Option<NaiveDateTime> {
    let minutes = YEARS.get(usize::try_from(year - FIRST_YEAR).ok()?)?[index];
    Some(NaiveDate::from_ymd_opt(year, 1, 1)?.and_hms_opt(0, 0, 0)? + Duration::minutes(minutes as i64))
}

/// The 24 terms of a solar year in date order.
pub fn of_year(year: i32) -> Vec<(&'static TermInfo, NaiveDateTime)> {
    TERMS.iter().enumerate().filter_map(|(i, info)| Some((info, at(year, i)?))).collect()
}

/// 입춘 of `year`, where 사주 changes the year.
pub fn ipchun(year: i32) -> Option<NaiveDateTime> {
    at(year, IPCHUN)
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Boknal {
    pub chobok: NaiveDate,
    pub jungbok: NaiveDate,
    pub malbok: NaiveDate,
}

/// 초복 and 중복 are the third and fourth 경일 (庚日) from 하지, 말복 the first
/// from 입추, both counted from the day of the term itself.
pub fn boknal(year: i32) -> Option<Boknal> {
    // First 경일 on or after a day; 경 is the seventh of the ten stems.
    let gyeong = |day: NaiveDate| day + Duration::days((6 - lunar::day_ganji_index(day) as i64 % 10).rem_euclid(10));
    let first = gyeong(at(year, HAJI)?.date());
    Some(Boknal { chobok: first + Duration::days(20), jungbok: first + Duration::days(30), malbok: gyeong(at(year, IPCHU)?.date()) })
}

/// 한식: 105 days after the 동지 of the year before.
pub fn hansik(year: i32) -> Option<NaiveDate> {
    Some(at(year - 1, DONGJI)?.date() + Duration::days(105))
}

#[cfg(test)]
mod tests {
    use chrono::Datelike;

    use super::*;

    fn times(year: i32) -> String {
        of_year(year).iter().map(|(_, d)| d.format("%-m/%-d %H:%M").to_string()).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn matches_published_times() {
        // 한국천문연구원 달력자료 (astro.kasi.re.kr), read 2026-12-25.
        assert_eq!(
            times(2025),
            "1/5 11:33, 1/20 05:00, 2/3 23:10, 2/18 19:07, 3/5 17:07, 3/20 18:01, 4/4 21:49, 4/20 04:56, 5/5 14:57, 5/21 03:55, \
             6/5 18:57, 6/21 11:42, 7/7 05:05, 7/22 22:29, 8/7 14:52, 8/23 05:34, 9/7 17:52, 9/23 03:19, 10/8 09:41, 10/23 12:51, \
             11/7 13:04, 11/22 10:36, 12/7 06:05, 12/22 00:03"
        );
        assert_eq!(
            times(2027),
            "1/5 23:10, 1/20 16:30, 2/4 10:46, 2/19 06:33, 3/6 04:40, 3/21 05:25, 4/5 09:17, 4/20 16:18, 5/6 02:25, 5/21 15:18, \
             6/6 06:26, 6/21 23:11, 7/7 16:37, 7/23 10:05, 8/8 02:27, 8/23 17:14, 9/8 05:28, 9/23 15:02, 10/8 21:17, 10/24 00:33, \
             11/8 00:39, 11/22 22:16, 12/7 17:38, 12/22 11:42"
        );
        assert_eq!(
            times(2028),
            "1/6 04:55, 1/20 22:22, 2/4 16:31, 2/19 12:26, 3/5 10:25, 3/20 11:17, 4/4 15:03, 4/19 22:09, 5/5 08:12, 5/20 21:10, \
             6/5 12:16, 6/21 05:02, 7/6 22:30, 7/22 15:54, 8/7 08:21, 8/22 23:01, 9/7 11:22, 9/22 20:45, 10/8 03:09, 10/23 06:13, \
             11/7 06:27, 11/22 03:54, 12/6 23:25, 12/21 17:20"
        );
        // 일본 국립천문대 (the same UTC+9), read 2026-12-25.
        assert_eq!(
            times(2026),
            "1/5 17:23, 1/20 10:45, 2/4 05:02, 2/19 00:52, 3/5 22:59, 3/20 23:46, 4/5 03:40, 4/20 10:39, 5/5 20:49, 5/21 09:37, \
             6/6 00:48, 6/21 17:25, 7/7 10:57, 7/23 04:13, 8/7 20:43, 8/23 11:19, 9/7 23:41, 9/23 09:05, 10/8 15:29, 10/23 18:38, \
             11/7 18:52, 11/22 16:23, 12/7 11:53, 12/22 05:50"
        );
        assert_eq!(
            times(2029),
            "1/5 10:42, 1/20 04:01, 2/3 22:21, 2/18 18:08, 3/5 16:18, 3/20 17:02, 4/4 20:58, 4/20 03:56, 5/5 14:08, 5/21 02:56, \
             6/5 18:10, 6/21 10:48, 7/7 04:22, 7/22 21:42, 8/7 14:12, 8/23 04:52, 9/7 17:12, 9/23 02:39, 10/8 08:58, 10/23 12:08, \
             11/7 12:17, 11/22 09:49, 12/7 05:14, 12/21 23:14"
        );
    }

    #[test]
    fn boknal_and_hansik_match_kasi() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        for (year, cho, jung, mal, hansik_day) in [
            (2025, (7, 20), (7, 30), (8, 9), (4, 5)),
            (2026, (7, 15), (7, 25), (8, 14), (4, 6)),
            (2027, (7, 20), (7, 30), (8, 9), (4, 6)),
            (2028, (7, 14), (7, 24), (8, 13), (4, 5)),
        ] {
            let b = boknal(year).unwrap();
            assert_eq!(b.chobok, d(year, cho.0, cho.1), "{year}");
            assert_eq!(b.jungbok, d(year, jung.0, jung.1), "{year}");
            assert_eq!(b.malbok, d(year, mal.0, mal.1), "{year}");
            assert_eq!(hansik(year).unwrap(), d(year, hansik_day.0, hansik_day.1), "{year}");
        }
    }

    #[test]
    fn table_covers_every_year_in_order() {
        assert_eq!(YEARS.len() as i32, LAST_YEAR - FIRST_YEAR + 1);
        for year in FIRST_YEAR..=LAST_YEAR {
            let terms = of_year(year);
            assert_eq!(terms.len(), 24);
            assert!(terms.iter().all(|(_, d)| d.year() == year));
            assert!(terms.windows(2).all(|w| (14..=16).contains(&(w[1].1 - w[0].1).num_days())), "{year}");
        }
        assert!(of_year(1900).is_empty() && of_year(2051).is_empty());
        assert_eq!(hansik(FIRST_YEAR), None);
    }
}
