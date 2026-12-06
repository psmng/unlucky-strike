//! 경제 출생증명서: what the Korean economy looked like in the month someone
//! was born, what 1 million won put away that month would be worth now, and
//! the crises they lived through ("인생의 언럭키 스트라이크").
//!
//! Pure computation over the `lh_*` history series that `jobs::history`
//! stores (monthly on the first of the month, KOSPI also yearly on January
//! 1), plus the latest daily won/dollar rate and KOSPI close. The handler
//! loads the rows; everything here is testable without a database.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::fx::fmt_num;

pub type Series = Vec<(NaiveDate, f64)>;

/// First birth year the pages cover (consumer prices start in 1965).
pub const FIRST_YEAR: i32 = 1965;
/// Seed money for the race.
pub const SEED: f64 = 1_000_000.0;

/// Metrics the pages read, all loaded in one query.
pub const METRICS: &[&str] = &["lh_usd", "lh_cpi", "lh_kospi_y", "lh_kospi", "lh_base", "lh_deposit", "lh_wti"];

#[derive(Default, Debug, Clone)]
pub struct History {
    pub usd: Series,
    pub cpi: Series,
    /// Year-end KOSPI close, stored on January 1 of that year.
    pub kospi_y: Series,
    /// Month-end KOSPI close (2000.02~).
    pub kospi: Series,
    pub base: Series,
    pub deposit: Series,
    pub wti: Series,
    /// Latest daily rate and close (fx_usd, mk_kospi), when collected.
    pub usd_now: Option<(NaiveDate, f64)>,
    pub kospi_now: Option<(NaiveDate, f64)>,
}

impl History {
    pub fn from_map(mut map: HashMap<String, Series>, usd_now: Option<(NaiveDate, f64)>, kospi_now: Option<(NaiveDate, f64)>) -> Self {
        let mut take = |m: &str| map.remove(m).unwrap_or_default();
        History {
            usd: take("lh_usd"),
            cpi: take("lh_cpi"),
            kospi_y: take("lh_kospi_y"),
            kospi: take("lh_kospi"),
            base: take("lh_base"),
            deposit: take("lh_deposit"),
            wti: take("lh_wti"),
            usd_now,
            kospi_now,
        }
    }

    pub fn has_data(&self) -> bool {
        !self.usd.is_empty() && !self.cpi.is_empty()
    }

    fn usd_latest(&self) -> Option<(NaiveDate, f64)> {
        self.usd_now.or_else(|| self.usd.last().copied())
    }

    fn kospi_latest(&self) -> Option<(NaiveDate, f64)> {
        self.kospi_now.or_else(|| self.kospi.last().copied())
    }

    /// KOSPI at a month: the month-end close from 2000, else the close at the
    /// end of the year before. Returns the value and what it is.
    fn kospi_at(&self, y: i32, m: u32) -> Option<(f64, String)> {
        if let Some(v) = at(&self.kospi, y, m) {
            return Some((v, format!("{y}년 {m}월 말 종가")));
        }
        at(&self.kospi_y, y - 1, 1).map(|v| (v, format!("{}년 말 종가", y - 1)))
    }
}

fn month_start(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).unwrap()
}

/// Value stored for a month (or a year, on January 1).
pub fn at(series: &Series, y: i32, m: u32) -> Option<f64> {
    let key = month_start(y, m);
    series.binary_search_by_key(&key, |p| p.0).ok().map(|i| series[i].1)
}

/// Latest value on or before a month, at most `max_back` months earlier.
fn at_or_before(series: &Series, y: i32, m: u32, max_back: i32) -> Option<(NaiveDate, f64)> {
    let key = month_start(y, m);
    let i = series.partition_point(|p| p.0 <= key);
    let (date, v) = *series.get(i.checked_sub(1)?)?;
    let gap = (y - date.year()) * 12 + m as i32 - date.month() as i32;
    (gap <= max_back).then_some((date, v))
}

/// Average of the values in a year and how many months it has.
fn year_avg(series: &Series, year: i32) -> Option<(f64, usize)> {
    let vals: Vec<f64> = series.iter().filter(|p| p.0.year() == year).map(|p| p.1).collect();
    (!vals.is_empty()).then(|| (vals.iter().sum::<f64>() / vals.len() as f64, vals.len()))
}

/// 만 나이 on a date.
pub fn age_on(birth: NaiveDate, on: NaiveDate) -> i32 {
    let mut age = on.year() - birth.year();
    if (on.month(), on.day()) < (birth.month(), birth.day()) {
        age -= 1;
    }
    age
}

const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
const STEMS: [&str; 10] = ["갑", "을", "병", "정", "무", "기", "경", "신", "임", "계"];
const BRANCHES: [&str; 12] = ["자", "축", "인", "묘", "진", "사", "오", "미", "신", "유", "술", "해"];
const ANIMALS: [&str; 12] = ["쥐", "소", "호랑이", "토끼", "용", "뱀", "말", "양", "원숭이", "닭", "개", "돼지"];
const COLORS: [&str; 5] = ["푸른", "붉은", "누런", "흰", "검은"];

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Ganji {
    /// 경오
    pub name: String,
    /// 말
    pub animal: &'static str,
    /// 흰 말띠
    pub label: String,
}

/// 간지 and 띠 of a year (the year starts at 입춘, around February 4).
pub fn ganji(year: i32) -> Ganji {
    let i = (year - 4).rem_euclid(60) as usize;
    let animal = ANIMALS[i % 12];
    Ganji { name: format!("{}{}", STEMS[i % 10], BRANCHES[i % 12]), animal, label: format!("{} {animal}띠", COLORS[(i % 10) / 2]) }
}

pub fn date_text(d: NaiveDate) -> String {
    format!("{}년 {}월 {}일 ({})", d.year(), d.month(), d.day(), WEEKDAYS[d.weekday().num_days_from_monday() as usize])
}

fn ym_text(d: NaiveDate) -> String {
    format!("{}년 {}월", d.year(), d.month())
}

/// Won amount in 만원 units: "341만원", "1억 2,340만원", "9,800원".
pub fn won(value: f64) -> String {
    let v = value.round();
    if v.abs() < 10_000.0 {
        return format!("{}원", fmt_num(v, 0));
    }
    if v < 1_000_000.0 {
        // "1만 3,900원": keep hundreds so small multiples stay visible.
        let hundreds = (v / 100.0).round();
        let man = (hundreds / 100.0).trunc();
        let rest = (hundreds - man * 100.0) * 100.0;
        return if rest >= 1.0 { format!("{}만 {}원", fmt_num(man, 0), fmt_num(rest, 0)) } else { format!("{}만원", fmt_num(man, 0)) };
    }
    let man = (v / 10_000.0).round();
    let eok = (man / 10_000.0).trunc();
    let rest = man - eok * 10_000.0;
    match (eok >= 1.0, rest >= 1.0) {
        (true, true) => format!("{}억 {}만원", fmt_num(eok, 0), fmt_num(rest, 0)),
        (true, false) => format!("{}억원", fmt_num(eok, 0)),
        _ => format!("{}만원", fmt_num(man, 0)),
    }
}

fn ratio_text(r: f64) -> String {
    if r >= 10.0 { format!("{}배", fmt_num(r, 0)) } else { format!("{}배", fmt_num(r, 1)) }
}

fn pct_text(p: f64) -> String {
    format!("{}{}%", if p > 0.0 { "+" } else { "" }, fmt_num(p, 1))
}

fn dir(p: f64) -> &'static str {
    if p > 0.05 {
        "up"
    } else if p < -0.05 {
        "down"
    } else {
        "flat"
    }
}

pub struct Crisis {
    pub year: i32,
    pub month: u32,
    pub title: &'static str,
    pub text: &'static str,
}

const fn c(year: i32, month: u32, title: &'static str, text: &'static str) -> Crisis {
    Crisis { year, month, title, text }
}

/// Economic shocks that hit Korea, oldest first.
pub static CRISES: &[Crisis] = &[
    c(1973, 10, "1차 석유파동", "중동전쟁 뒤 산유국이 생산을 줄이며 원유 값이 몇 달 만에 네 배 가까이 올랐습니다."),
    c(1979, 1, "2차 석유파동", "이란 혁명으로 유가가 다시 뛰었고, 1980년 한국 경제는 마이너스 성장과 높은 물가를 함께 겪었습니다."),
    c(1997, 11, "IMF 외환위기", "11월 21일 정부가 IMF 구제금융을 신청했습니다. 환율이 치솟고 기업 연쇄 부도와 대량 실업이 이어졌습니다."),
    c(2000, 3, "닷컴 버블 붕괴", "인터넷 기업 주가가 꺼지며 코스닥이 1년 사이 고점 대비 크게 무너졌습니다."),
    c(2001, 9, "9·11 테러", "미국 테러 다음 날 코스피가 하루에 10% 넘게 떨어졌습니다."),
    c(2003, 3, "카드대란", "무분별한 신용카드 발급의 부실이 터지며 카드사 위기와 신용불량자 급증이 이어졌습니다."),
    c(2008, 9, "글로벌 금융위기", "리먼 브라더스 파산(9월 15일)으로 세계 금융시장이 얼어붙고 원화 가치와 주가가 함께 급락했습니다."),
    c(2011, 8, "미국 신용등급 강등", "미국 국가신용등급이 처음 강등되고 유럽 재정위기가 겹쳐 세계 증시가 흔들렸습니다."),
    c(2020, 3, "코로나19 폭락", "감염병 공포로 코스피가 한 달 새 1,500선 아래까지 밀렸다가 이후 빠르게 회복했습니다."),
    c(2022, 6, "고물가·금리 급등", "물가가 치솟자 미국과 한국이 기준금리를 빠르게 올렸고 주식과 채권, 집값이 함께 내렸습니다."),
];

#[derive(Serialize, Debug, Clone)]
pub struct CrisisView {
    pub when: String,
    pub year: i32,
    pub title: &'static str,
    pub text: &'static str,
    pub age: Option<i32>,
    pub usd: Option<String>,
}

fn crisis_view(h: &History, cr: &Crisis, birth: Option<NaiveDate>) -> CrisisView {
    let on = NaiveDate::from_ymd_opt(cr.year, cr.month, 15).unwrap();
    CrisisView {
        when: format!("{}년 {}월", cr.year, cr.month),
        year: cr.year,
        title: cr.title,
        text: cr.text,
        age: birth.map(|b| age_on(b, on)),
        usd: at(&h.usd, cr.year, cr.month).map(|v| format!("{}원", fmt_num(v, 1))),
    }
}

/// Crises that happened in a year (for the year pages).
pub fn crises_in(h: &History, year: i32) -> Vec<CrisisView> {
    CRISES.iter().filter(|c| c.year == year).map(|c| crisis_view(h, c, None)).collect()
}

/// Badge for how many crises someone has lived through.
pub fn badge(count: usize) -> &'static str {
    match count {
        0 => "위기를 아직 모르는 행운아",
        1 | 2 => "첫 위기를 넘긴 새싹",
        3 | 4 => "위기를 견딘 버팀목",
        5 | 6 => "산전수전 경제 생존자",
        7 | 8 => "위기 단골 베테랑",
        _ => "전설의 언럭키 스트라이커",
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct StatRow {
    pub label: &'static str,
    pub then: String,
    pub then_note: String,
    pub now: String,
    pub now_note: String,
    pub change: String,
    pub dir: &'static str,
}

#[derive(Serialize, Debug, Clone)]
pub struct Lane {
    pub key: &'static str,
    pub label: &'static str,
    pub value: f64,
    pub text: String,
    pub multiple: String,
    pub note: String,
    /// Bar width in percent of the largest value.
    pub width: f64,
    pub winner: bool,
}

#[derive(Serialize, Debug, Clone)]
pub struct Strike {
    pub title: &'static str,
    pub when: String,
    pub value: String,
    pub age: i32,
}

#[derive(Serialize, Debug, Clone)]
pub struct Report {
    pub iso: String,
    pub date_text: String,
    pub year: i32,
    pub month: u32,
    pub age: i32,
    pub days: i64,
    pub days_text: String,
    pub ganji: Ganji,
    /// Born before 입춘: the 띠 is the previous year's.
    pub before_ipchun: bool,
    pub serial: String,
    pub usd_then: String,
    pub stats: Vec<StatRow>,
    /// 1만원 then, in today's prices.
    pub money_now: String,
    pub cpi_multiple: String,
    pub lanes: Vec<Lane>,
    /// Money needed now to buy what 100만원 bought then.
    pub baseline: String,
    pub baseline_width: f64,
    pub winner: String,
    /// Winner with its subject particle: "달러로 환전이".
    pub winner_subject: String,
    pub strikes: Vec<Strike>,
    pub crises: Vec<CrisisView>,
    pub crisis_count: usize,
    pub badge: &'static str,
    /// Last month the monthly series reach (CPI), "2026년 11월".
    pub as_of: String,
}

/// Why a date cannot be shown.
#[derive(Debug, PartialEq)]
pub enum DateError {
    Invalid,
    TooEarly,
    Future,
    NoData,
}

impl DateError {
    pub fn message(&self) -> String {
        match self {
            DateError::Invalid => "날짜를 YYYY-MM-DD 형식으로 입력해 주세요.".into(),
            DateError::TooEarly => format!("{FIRST_YEAR}년 1월 1일 이후 날짜만 볼 수 있습니다(물가 통계가 {FIRST_YEAR}년부터 있습니다)."),
            DateError::Future => "오늘 이후 날짜는 아직 볼 수 없습니다.".into(),
            DateError::NoData => "이 달의 통계가 아직 수집되지 않았습니다. 다음 수집 뒤 다시 확인해 주세요.".into(),
        }
    }
}

pub fn parse_birth(raw: &str, today: NaiveDate) -> Result<NaiveDate, DateError> {
    let d = NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| DateError::Invalid)?;
    if d.year() < FIRST_YEAR {
        return Err(DateError::TooEarly);
    }
    if d > today {
        return Err(DateError::Future);
    }
    Ok(d)
}

/// Whole report for a birth date.
pub fn report(h: &History, birth: NaiveDate, today: NaiveDate) -> Result<Report, DateError> {
    let (y, m) = (birth.year(), birth.month());
    // Births in the last month or two fall back to the latest published month.
    let (usd_date, usd_then) = at_or_before(&h.usd, y, m, 3).ok_or(DateError::NoData)?;
    let (_, cpi_then) = at_or_before(&h.cpi, y, m, 3).ok_or(DateError::NoData)?;
    let (cpi_date, cpi_now) = *h.cpi.last().ok_or(DateError::NoData)?;
    let (usd_now_date, usd_now) = h.usd_latest().ok_or(DateError::NoData)?;
    let cpi_ratio = cpi_now / cpi_then;

    let mut stats = vec![StatRow {
        label: "원/달러 환율",
        then: format!("{}원", fmt_num(usd_then, 1)),
        then_note: format!("{} 평균", ym_text(usd_date)),
        now: format!("{}원", fmt_num(usd_now, 1)),
        now_note: usd_now_date.to_string(),
        change: pct_text((usd_now / usd_then - 1.0) * 100.0),
        dir: dir(usd_now / usd_then - 1.0),
    }];
    let kospi_then = h.kospi_at(y, m);
    let kospi_now = h.kospi_latest();
    if let (Some((kt, note)), Some((kd, kn))) = (&kospi_then, kospi_now) {
        stats.push(StatRow {
            label: "코스피",
            then: fmt_num(*kt, 2),
            then_note: note.clone(),
            now: fmt_num(kn, 2),
            now_note: kd.to_string(),
            change: ratio_text(kn / kt),
            dir: dir(kn / kt - 1.0),
        });
    }
    stats.push(StatRow {
        label: "소비자물가지수",
        then: fmt_num(cpi_then, 2),
        then_note: "2020년 = 100".into(),
        now: fmt_num(cpi_now, 2),
        now_note: ym_text(cpi_date),
        change: ratio_text(cpi_ratio),
        dir: dir(cpi_ratio - 1.0),
    });
    let rate_row = |label: &'static str, s: &Series, since: &str| {
        let (nd, nv) = *s.last()?;
        let (then, then_note) = match at_or_before(s, y, m, 1) {
            Some((d, v)) => (format!("{}%", fmt_num(v, 2)), ym_text(d)),
            None => ("-".to_string(), format!("{since}부터 집계")),
        };
        let change = at_or_before(s, y, m, 1).map(|(_, v)| format!("{}%p", pct_text(nv - v).trim_end_matches('%'))).unwrap_or_default();
        Some(StatRow { label, then, then_note, now: format!("{}%", fmt_num(nv, 2)), now_note: ym_text(nd), change, dir: "flat" })
    };
    stats.extend(rate_row("한국은행 기준금리", &h.base, "1999년 5월"));
    stats.extend(rate_row("정기예금 금리", &h.deposit, "1996년 1월"));
    if let Some((wd, wv)) = h.wti.last().copied() {
        let then = at_or_before(&h.wti, y, m, 1);
        stats.push(StatRow {
            label: "국제유가(WTI)",
            then: then.map(|(_, v)| format!("{}달러", fmt_num(v, 2))).unwrap_or_else(|| "-".into()),
            then_note: then.map(|(d, _)| format!("{} 평균", ym_text(d))).unwrap_or_else(|| "1986년부터 집계".into()),
            now: format!("{}달러", fmt_num(wv, 2)),
            now_note: format!("{} 평균", ym_text(wd)),
            change: then.map(|(_, v)| ratio_text(wv / v)).unwrap_or_default(),
            dir: then.map(|(_, v)| dir(wv / v - 1.0)).unwrap_or("flat"),
        });
    }

    // The race: 100만원 in the birth month.
    let mut lanes = vec![
        Lane {
            key: "cash",
            label: "장롱 속 현금",
            value: SEED,
            text: String::new(),
            multiple: String::new(),
            note: format!("지금 물가로는 {}어치", won(SEED / cpi_ratio)),
            width: 0.0,
            winner: false,
        },
        Lane {
            key: "usd",
            label: "달러로 환전",
            value: SEED / usd_then * usd_now,
            text: String::new(),
            multiple: String::new(),
            note: format!("1달러 {}원에 사서 {}원에 되팔기", fmt_num(usd_then, 1), fmt_num(usd_now, 1)),
            width: 0.0,
            winner: false,
        },
    ];
    if let (Some((kt, note)), Some((_, kn))) = (&kospi_then, kospi_now) {
        lanes.push(Lane {
            key: "kospi",
            label: "코스피 지수",
            value: SEED * kn / kt,
            text: String::new(),
            multiple: String::new(),
            note: format!("{note} {} → 최근 {} (배당 제외)", fmt_num(*kt, 2), fmt_num(kn, 2)),
            width: 0.0,
            winner: false,
        });
    }
    if let Some((first, _)) = h.deposit.first().copied() {
        let start = month_start(y, m).max(first);
        let value = h.deposit.iter().filter(|p| p.0 >= start).fold(SEED, |acc, p| acc * (1.0 + p.1 / 100.0 / 12.0));
        let note = if month_start(y, m) < first {
            format!("{}까지는 현금으로 두고, 그 뒤 매달 그 달 정기예금 평균 금리로 굴린 세전 금액", ym_text(first))
        } else {
            "매달 그 달 정기예금 평균 금리로 굴린 세전 금액".to_string()
        };
        lanes.push(Lane {
            key: "deposit",
            label: "은행 정기예금",
            value,
            text: String::new(),
            multiple: String::new(),
            note,
            width: 0.0,
            winner: false,
        });
    }
    let baseline = SEED * cpi_ratio;
    let top = lanes.iter().map(|l| l.value).fold(baseline, f64::max);
    let best = lanes.iter().map(|l| l.value).fold(f64::MIN, f64::max);
    for l in &mut lanes {
        l.text = won(l.value);
        l.multiple = ratio_text(l.value / SEED);
        l.width = (l.value / top * 1000.0).round() / 10.0;
        l.winner = l.value == best;
    }
    let winner = lanes.iter().find(|l| l.winner).map(|l| l.label).unwrap_or_default().to_string();

    // Lifetime 언럭키 스트라이크 from the data.
    let born = month_start(y, m);
    let mut strikes = Vec::new();
    if let Some((d, v)) = h.usd.iter().filter(|p| p.0 >= born).copied().max_by(|a, b| a.1.total_cmp(&b.1)) {
        if d > born {
            strikes.push(Strike {
                title: "원화가 가장 약했던 달",
                when: ym_text(d),
                value: format!("1달러 {}원", fmt_num(v, 1)),
                age: age_on(birth, d.with_day(15).unwrap()),
            });
        }
    }
    let worst_year = h
        .kospi_y
        .windows(2)
        .filter(|w| w[1].0.year() > y && w[1].0.year() == w[0].0.year() + 1)
        .map(|w| (w[1].0.year(), (w[1].1 / w[0].1 - 1.0) * 100.0))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((wy, p)) = worst_year.filter(|w| w.1 < 0.0) {
        strikes.push(Strike {
            title: "코스피가 가장 많이 떨어진 해",
            when: format!("{wy}년"),
            value: format!("한 해 {}", pct_text(p)),
            age: age_on(birth, NaiveDate::from_ymd_opt(wy, 12, 31).unwrap()),
        });
    }
    let inflation = (y + 1..=cpi_date.year())
        .filter_map(|yr| {
            let (now, n) = year_avg(&h.cpi, yr)?;
            let (prev, pn) = year_avg(&h.cpi, yr - 1)?;
            (n == 12 && pn == 12).then(|| (yr, (now / prev - 1.0) * 100.0))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((iy, p)) = inflation.filter(|i| i.1 > 0.0) {
        strikes.push(Strike {
            title: "물가가 가장 많이 뛴 해",
            when: format!("{iy}년"),
            value: format!("소비자물가 {}", pct_text(p)),
            age: age_on(birth, NaiveDate::from_ymd_opt(iy, 7, 1).unwrap()),
        });
    }

    let crises: Vec<CrisisView> = CRISES
        .iter()
        .filter(|cr| month_start(cr.year, cr.month) >= born && cr.year <= today.year())
        .map(|cr| crisis_view(h, cr, Some(birth)))
        .collect();
    let crisis_count = crises.len();
    let before_ipchun = (m, birth.day()) < (2, 4);
    Ok(Report {
        iso: birth.to_string(),
        date_text: date_text(birth),
        year: y,
        month: m,
        age: age_on(birth, today),
        days: (today - birth).num_days(),
        days_text: fmt_num((today - birth).num_days() as f64, 0),
        ganji: ganji(if before_ipchun { y - 1 } else { y }),
        before_ipchun,
        serial: format!("US-{}-{:03}", birth.format("%Y%m%d"), (birth.ordinal() * 7 + birth.year() as u32) % 1000),
        usd_then: fmt_num(usd_then, 1),
        stats,
        money_now: won(10_000.0 * cpi_ratio),
        cpi_multiple: ratio_text(cpi_ratio),
        lanes,
        baseline: won(baseline),
        baseline_width: (baseline / top * 1000.0).round() / 10.0,
        winner_subject: crate::fx::josa(&winner, "이", "가"),
        winner,
        strikes,
        crises,
        crisis_count,
        badge: badge(crisis_count),
        as_of: ym_text(cpi_date),
    })
}

#[derive(Serialize, Debug, Clone)]
pub struct MonthRow {
    pub month: u32,
    pub usd: String,
    pub kospi: String,
    pub base: String,
    pub deposit: String,
    pub wti: String,
    pub cpi: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct YearReport {
    pub year: i32,
    pub ganji: Ganji,
    /// 만 나이 range this year for people born that year.
    pub age_low: i32,
    pub age_high: i32,
    pub usd_avg: Option<String>,
    pub usd_high: Option<(String, String)>,
    pub usd_low: Option<(String, String)>,
    pub kospi_close: Option<String>,
    pub kospi_change: Option<String>,
    pub kospi_dir: &'static str,
    pub inflation: Option<String>,
    pub money_now: Option<String>,
    pub cpi_multiple: Option<String>,
    pub base_end: Option<String>,
    pub deposit_avg: Option<String>,
    pub wti_avg: Option<String>,
    pub months: Vec<MonthRow>,
    pub crises: Vec<CrisisView>,
    pub has_data: bool,
}

fn cell(v: Option<f64>, decimals: usize) -> String {
    v.map(|v| fmt_num(v, decimals)).unwrap_or_else(|| "-".into())
}

fn avg_text(s: &Series, year: i32, decimals: usize) -> Option<String> {
    year_avg(s, year).map(|(v, _)| fmt_num(v, decimals))
}

pub fn year_report(h: &History, year: i32, today: NaiveDate) -> YearReport {
    let usd: Vec<(NaiveDate, f64)> = h.usd.iter().filter(|p| p.0.year() == year).copied().collect();
    let pick = |best: Option<&(NaiveDate, f64)>| best.map(|(d, v)| (format!("{}월", d.month()), fmt_num(*v, 1)));
    let kospi_close = at(&h.kospi_y, year, 1);
    let kospi_change = kospi_close.zip(at(&h.kospi_y, year - 1, 1)).map(|(a, b)| (a / b - 1.0) * 100.0);
    let inflation = year_avg(&h.cpi, year)
        .zip(year_avg(&h.cpi, year - 1))
        .filter(|(a, b)| a.1 == 12 && b.1 == 12)
        .map(|(a, b)| (a.0 / b.0 - 1.0) * 100.0);
    let cpi_ratio = year_avg(&h.cpi, year).zip(h.cpi.last()).map(|((avg, _), last)| last.1 / avg);
    let months = (1..=12u32)
        .map(|m| MonthRow {
            month: m,
            usd: cell(at(&h.usd, year, m), 1),
            kospi: cell(at(&h.kospi, year, m), 2),
            base: cell(at(&h.base, year, m), 2),
            deposit: cell(at(&h.deposit, year, m), 2),
            wti: cell(at(&h.wti, year, m), 2),
            cpi: cell(at(&h.cpi, year, m), 2),
        })
        .filter(|r| r.usd != "-" || r.cpi != "-")
        .collect::<Vec<_>>();
    let this_year_age = today.year() - year;
    YearReport {
        year,
        ganji: ganji(year),
        age_low: (this_year_age - 1).max(0),
        age_high: this_year_age,
        usd_avg: avg_text(&h.usd, year, 1),
        usd_high: pick(usd.iter().max_by(|a, b| a.1.total_cmp(&b.1))),
        usd_low: pick(usd.iter().min_by(|a, b| a.1.total_cmp(&b.1))),
        kospi_close: kospi_close.map(|v| fmt_num(v, 2)),
        kospi_change: kospi_change.map(pct_text),
        kospi_dir: kospi_change.map(|p| dir(p)).unwrap_or("flat"),
        inflation: inflation.map(pct_text),
        money_now: cpi_ratio.map(|r| won(10_000.0 * r)),
        cpi_multiple: cpi_ratio.map(ratio_text),
        base_end: h.base.iter().filter(|p| p.0.year() == year).last().map(|p| format!("{}%", fmt_num(p.1, 2))),
        deposit_avg: avg_text(&h.deposit, year, 2).map(|v| format!("{v}%")),
        wti_avg: avg_text(&h.wti, year, 2).map(|v| format!("{v}달러")),
        has_data: !months.is_empty(),
        months,
        crises: crises_in(h, year),
    }
}

/// Years with their own page.
pub fn years(today: NaiveDate) -> std::ops::RangeInclusive<i32> {
    FIRST_YEAR..=today.year()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// Monthly series from 1965 to 2026-11 growing by `step` per month.
    fn monthly(from: (i32, u32), start: f64, step: f64) -> Series {
        let mut out = Vec::new();
        let (mut y, mut m) = from;
        let mut v = start;
        while (y, m) <= (2026, 11) {
            out.push((d(y, m, 1), v));
            v += step;
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
        out
    }

    fn history() -> History {
        let mut usd = monthly((1964, 5), 300.0, 1.5);
        // A spike like December 1997.
        if let Some(p) = usd.iter_mut().find(|p| p.0 == d(1997, 12, 1)) {
            p.1 = 1484.1;
        }
        let kospi_y: Series =
            (1976..=2025).map(|yr| (d(yr, 1, 1), if yr == 2008 { 1124.47 } else { 100.0 + (yr - 1976) as f64 * 40.0 })).collect();
        History {
            usd,
            cpi: monthly((1965, 1), 3.0, 0.15),
            kospi_y,
            kospi: monthly((2000, 2), 900.0, 5.0),
            base: monthly((1999, 5), 4.75, 0.0),
            deposit: monthly((1996, 1), 3.0, 0.0),
            wti: monthly((1986, 1), 20.0, 0.1),
            usd_now: Some((d(2026, 12, 4), 1400.0)),
            kospi_now: Some((d(2026, 12, 4), 2500.0)),
        }
    }

    #[test]
    fn ganji_and_ddi() {
        assert_eq!(ganji(1984).name, "갑자");
        assert_eq!(ganji(1990).label, "흰 말띠");
        assert_eq!(ganji(2026).label, "붉은 말띠");
        assert_eq!(ganji(2019).label, "누런 돼지띠");
        assert_eq!(ganji(1965).name, "을사");
    }

    #[test]
    fn won_text() {
        assert_eq!(won(1_000_000.0), "100만원");
        assert_eq!(won(3_412_345.0), "341만원");
        assert_eq!(won(123_456_789.0), "1억 2,346만원");
        assert_eq!(won(200_000_000.0), "2억원");
        assert_eq!(won(9_800.0), "9,800원");
        assert_eq!(won(13_912.0), "1만 3,900원");
        assert_eq!(won(29_990.0), "3만원");
        assert_eq!(won(999_990.0), "100만원");
    }

    #[test]
    fn ages() {
        assert_eq!(age_on(d(1990, 5, 12), d(2026, 5, 11)), 35);
        assert_eq!(age_on(d(1990, 5, 12), d(2026, 5, 12)), 36);
    }

    #[test]
    fn parses_birth_dates() {
        let today = d(2026, 12, 6);
        assert_eq!(parse_birth("1990-05-12", today), Ok(d(1990, 5, 12)));
        assert_eq!(parse_birth("1964-12-31", today), Err(DateError::TooEarly));
        assert_eq!(parse_birth("2027-01-01", today), Err(DateError::Future));
        assert_eq!(parse_birth("1990-13-01", today), Err(DateError::Invalid));
    }

    #[test]
    fn full_report() {
        let h = history();
        let r = report(&h, d(1990, 5, 12), d(2026, 12, 6)).unwrap();
        assert_eq!(r.date_text, "1990년 5월 12일 (토)");
        assert_eq!(r.age, 36);
        assert_eq!(r.ganji.label, "흰 말띠");
        assert!(!r.before_ipchun);
        // Pre-2000 KOSPI uses the previous year-end close.
        let kospi = r.stats.iter().find(|s| s.label == "코스피").unwrap();
        assert_eq!(kospi.then_note, "1989년 말 종가");
        // Rates that did not exist yet.
        let base = r.stats.iter().find(|s| s.label == "한국은행 기준금리").unwrap();
        assert_eq!(base.then, "-");
        let keys: Vec<_> = r.lanes.iter().map(|l| l.key).collect();
        assert_eq!(keys, ["cash", "usd", "kospi", "deposit"]);
        assert_eq!(r.lanes.iter().filter(|l| l.winner).count(), 1);
        assert!(r.lanes.iter().all(|l| l.width > 0.0 && l.width <= 100.0));
        assert!(r.lanes[3].note.starts_with("1996년 1월까지는"));
        // IMF month is the weakest won; 2008 the worst KOSPI year.
        assert_eq!(r.strikes[0].when, "1997년 12월");
        assert_eq!(r.strikes[0].age, 7);
        assert_eq!(r.strikes[1].when, "2008년");
        // Crises from 1997 on: 8 of them.
        assert_eq!(r.crisis_count, 8);
        assert_eq!(r.crises[0].title, "IMF 외환위기");
        assert_eq!(r.crises[0].age, Some(7));
        assert_eq!(r.badge, "위기 단골 베테랑");
    }

    #[test]
    fn early_january_birth_takes_previous_ddi_and_recent_birth_falls_back() {
        let h = history();
        let r = report(&h, d(1991, 1, 20), d(2026, 12, 6)).unwrap();
        assert!(r.before_ipchun);
        assert_eq!(r.ganji.label, "흰 말띠");
        // December 2026 has no monthly figure yet: November is used.
        let r = report(&h, d(2026, 12, 1), d(2026, 12, 6)).unwrap();
        assert_eq!(r.stats[0].then_note, "2026년 11월 평균");
        assert_eq!(r.crisis_count, 0);
        assert!(report(&History::default(), d(1990, 5, 12), d(2026, 12, 6)).is_err());
    }

    #[test]
    fn year_pages() {
        let h = history();
        let y = year_report(&h, 1997, d(2026, 12, 6));
        assert_eq!(y.months.len(), 12);
        assert_eq!(y.usd_high, Some(("12월".into(), "1,484.1".into())));
        assert_eq!(y.crises.len(), 1);
        assert!(y.inflation.is_some() && y.money_now.is_some() && y.kospi_change.is_some());
        assert_eq!((y.age_low, y.age_high), (28, 29));
        let empty = year_report(&History::default(), 1997, d(2026, 12, 6));
        assert!(!empty.has_data);
    }
}
