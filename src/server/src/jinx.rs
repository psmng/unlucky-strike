//! 징크스 연구소: stock market superstitions tested on KOSPI data.
//!
//! Daily closes since 1995 (`lh_kospi_d`) and year-end closes since 1976
//! (`lh_kospi_y`), both stored by `jobs::history`. Each jinx compares a group
//! of returns (Friday the 13th, Mondays, Januarys ...) with the rest using
//! Welch's t statistic and turns it into a verdict. Pure computation; the
//! handler loads the rows.

use chrono::{Datelike, NaiveDate, Weekday};
use serde::Serialize;

use crate::fx::fmt_num;

pub type Series = Vec<(NaiveDate, f64)>;

pub const DAILY_METRIC: &str = "lh_kospi_d";
pub const YEARLY_METRIC: &str = "lh_kospi_y";
/// Calendar dates need this many years of data to be ranked.
pub const MIN_DAY_SAMPLES: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ret {
    pub date: NaiveDate,
    /// Percent change from the previous trading day.
    pub r: f64,
}

/// Day-over-day percent changes.
pub fn returns(closes: &Series) -> Vec<Ret> {
    closes.windows(2).filter(|w| w[0].1 > 0.0).map(|w| Ret { date: w[1].0, r: (w[1].1 / w[0].1 - 1.0) * 100.0 }).collect()
}

pub struct Data {
    pub daily: Series,
    pub rets: Vec<Ret>,
    pub yearly: Series,
}

impl Data {
    pub fn new(daily: Series, yearly: Series) -> Self {
        let rets = returns(&daily);
        Data { daily, rets, yearly }
    }
    pub fn has_data(&self) -> bool {
        self.rets.len() > 250
    }
    pub fn first_year(&self) -> Option<i32> {
        self.daily.first().map(|p| p.0.year())
    }
    pub fn last_date(&self) -> Option<NaiveDate> {
        self.daily.last().map(|p| p.0)
    }
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Stat {
    pub n: usize,
    pub mean: f64,
    /// Share of positive values, 0..1.
    pub up: f64,
    pub sd: f64,
    pub mean_text: String,
    pub up_text: String,
}

pub fn stat(xs: &[f64]) -> Stat {
    let n = xs.len();
    if n == 0 {
        return Stat { mean_text: "-".into(), up_text: "-".into(), ..Default::default() };
    }
    let mean = xs.iter().sum::<f64>() / n as f64;
    let sd = if n > 1 { (xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt() } else { 0.0 };
    let up = xs.iter().filter(|x| **x > 0.0).count() as f64 / n as f64;
    Stat { n, mean, up, sd, mean_text: pct(mean, 2), up_text: format!("{}%", fmt_num(up * 100.0, 1)) }
}

/// Welch's t statistic of a against b (0 when either is too small).
pub fn welch_t(a: &Stat, b: &Stat) -> f64 {
    if a.n < 2 || b.n < 2 {
        return 0.0;
    }
    let se = (a.sd.powi(2) / a.n as f64 + b.sd.powi(2) / b.n as f64).sqrt();
    if se == 0.0 { 0.0 } else { (a.mean - b.mean) / se }
}

pub fn pct(v: f64, decimals: usize) -> String {
    let v = if v.abs() < 0.5 * 10f64.powi(-(decimals as i32)) { 0.0 } else { v };
    format!("{}{}%", if v > 0.0 { "+" } else { "" }, fmt_num(v, decimals))
}

fn dir(v: f64) -> &'static str {
    if v > 0.0 {
        "up"
    } else if v < 0.0 {
        "down"
    } else {
        "flat"
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Verdict {
    pub key: &'static str,
    pub label: &'static str,
    pub text: &'static str,
}

/// t in the direction the jinx claims (sign -1 = "goes down").
pub fn verdict(t: f64, sign: i8, n: usize) -> Verdict {
    if n < 10 {
        return Verdict { key: "unknown", label: "판정 보류", text: "표본이 너무 적어 판단할 수 없습니다." };
    }
    let s = t * sign as f64;
    if s >= 2.0 {
        Verdict {
            key: "fact", label: "근거 있음", text: "징크스와 같은 방향이고, 우연으로 보기 어려운 차이입니다."
        }
    } else if s >= 1.0 {
        Verdict { key: "lean", label: "약한 경향", text: "같은 방향이지만 차이가 작아 우연일 수도 있습니다." }
    } else if s <= -2.0 {
        Verdict { key: "reverse", label: "정반대", text: "오히려 징크스와 반대로 움직였고, 차이도 뚜렷합니다." }
    } else {
        Verdict { key: "myth", label: "미신", text: "평소와 의미 있는 차이가 없습니다." }
    }
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Table {
    pub caption: String,
    pub headers: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
    /// Index of the row to highlight.
    pub mark: Vec<usize>,
}

pub struct Jinx {
    pub slug: &'static str,
    pub title: &'static str,
    /// The superstition as people say it.
    pub claim: &'static str,
    /// Claimed direction: -1 bad, +1 good.
    pub sign: i8,
    /// What one observation is.
    pub unit: &'static str,
    pub group_label: &'static str,
    pub rest_label: &'static str,
    /// Where the jinx comes from and how it was tested.
    pub origin: &'static str,
    pub method: &'static str,
    pub keywords: &'static str,
}

pub static JINXES: &[Jinx] = &[
    Jinx {
        slug: "friday-13th",
        title: "13일의 금요일",
        claim: "13일의 금요일에는 주가가 떨어진다",
        sign: -1,
        unit: "하루 등락률",
        group_label: "13일의 금요일",
        rest_label: "나머지 거래일",
        origin: "서양에서 가장 유명한 불길한 날입니다. 최후의 만찬에 13명이 앉았다는 이야기, 금요일에 처형이 많았다는 전승 등이 겹쳐 생긴 미신으로, 공포영화 제목으로도 잘 알려져 있습니다.",
        method: "13일이 금요일이었던 거래일의 코스피 등락률을 나머지 모든 거래일과 비교했습니다.",
        keywords: "13일의 금요일 주식 코스피 징크스",
    },
    Jinx {
        slug: "monday-effect",
        title: "월요일 효과",
        claim: "월요일에는 주가가 약하다(블루 먼데이)",
        sign: -1,
        unit: "하루 등락률",
        group_label: "월요일",
        rest_label: "화~금요일",
        origin: "주말 동안 쌓인 나쁜 소식이 월요일에 한꺼번에 반영된다는 설명으로, 1980년대 미국 연구에서 '주말 효과'라는 이름으로 알려졌습니다. 1987년 10월 19일 블랙 먼데이도 월요일이었습니다.",
        method: "월요일(연휴 뒤 첫 거래일이 아닌 실제 월요일) 등락률을 화~금요일과 비교했습니다. 아래 표에서 요일별 성적도 볼 수 있습니다.",
        keywords: "월요일 효과 블루먼데이 요일별 주가 코스피 요일 효과",
    },
    Jinx {
        slug: "unlucky-four",
        title: "숫자 4의 저주",
        claim: "4일, 14일, 24일에는 주가가 떨어진다",
        sign: -1,
        unit: "하루 등락률",
        group_label: "4·14·24일",
        rest_label: "나머지 날짜",
        origin: "숫자 4는 죽을 사(死)와 소리가 같아 한국, 중국, 일본에서 꺼립니다. 엘리베이터에 4층 대신 F를 쓰는 건물이 있을 정도입니다.",
        method: "매달 4일, 14일, 24일이 거래일이었던 날의 등락률을 나머지 날짜와 비교했습니다. 아래 표는 1~31일 날짜별 성적입니다.",
        keywords: "숫자 4 불길 사 징크스 4일 주가",
    },
    Jinx {
        slug: "october-crash",
        title: "10월 폭락설",
        claim: "10월은 주식에 위험한 달이다",
        sign: -1,
        unit: "한 달 등락률",
        group_label: "10월",
        rest_label: "나머지 달",
        origin: "1929년 대공황의 시작, 1987년 블랙 먼데이, 2008년 금융위기 때의 폭락이 모두 10월에 일어나 생긴 속설입니다. 마크 트웨인의 '10월은 주식 투기에 특히 위험한 달'이라는 농담으로도 유명합니다.",
        method: "달마다 월말 종가 기준 한 달 등락률을 구해 10월과 나머지 달을 비교했습니다.",
        keywords: "10월 폭락 10월 징크스 블랙먼데이 10월 주가",
    },
    Jinx {
        slug: "january-effect",
        title: "1월 효과",
        claim: "1월에는 주가가 오른다",
        sign: 1,
        unit: "한 달 등락률",
        group_label: "1월",
        rest_label: "나머지 달",
        origin: "연말에 세금 때문에 판 주식을 새해에 다시 사고, 새해 기대감이 겹쳐 1월에 주가가 오른다는 이론입니다. 미국 소형주에서 처음 관찰됐습니다.",
        method: "달마다 월말 종가 기준 한 달 등락률을 구해 1월과 나머지 달을 비교했습니다.",
        keywords: "1월 효과 1월 주가 연초 효과 코스피",
    },
    Jinx {
        slug: "sell-in-may",
        title: "5월에 팔고 떠나라",
        claim: "5~10월은 11~4월보다 수익이 나쁘다",
        sign: -1,
        unit: "반년 등락률",
        group_label: "5~10월",
        rest_label: "11~4월",
        origin: "영국 증권가 격언 'Sell in May and go away'에서 왔습니다. 여름휴가철에 거래가 줄고 하반기 실적 우려가 겹친다는 설명이 붙습니다.",
        method: "해마다 4월 말~10월 말(5~10월)과 10월 말~다음 해 4월 말(11~4월)의 등락률을 구해 비교했습니다.",
        keywords: "셀인메이 sell in may 5월에 팔아라 할로윈 효과",
    },
    Jinx {
        slug: "santa-rally",
        title: "산타 랠리",
        claim: "연말연시에는 주가가 오른다",
        sign: 1,
        unit: "7거래일 등락률",
        group_label: "산타 랠리 기간",
        rest_label: "평소 7거래일",
        origin: "1972년 미국 '주식 투자자 연감'이 정의한 말로, 한 해의 마지막 5거래일과 새해 첫 2거래일에 주가가 오른다는 현상입니다. 연말 보너스와 낙관적인 분위기가 이유로 꼽힙니다.",
        method: "해마다 12월 마지막 5거래일과 다음 해 첫 2거래일, 모두 7거래일 동안의 등락률을 구해 평소 7거래일 구간(겹치지 않게 나눈)과 비교했습니다.",
        keywords: "산타랠리 산타 랠리 연말 랠리 연말 주가",
    },
    Jinx {
        slug: "turn-of-month",
        title: "월말·월초 효과",
        claim: "월말과 월초에는 주가가 오른다",
        sign: 1,
        unit: "하루 등락률",
        group_label: "월말 1일 + 월초 3일",
        rest_label: "나머지 거래일",
        origin: "월급, 연금, 펀드 적립금 같은 돈이 월말과 월초에 몰려 들어온다는 설명입니다. 미국 연구에서 '월 전환 효과'로 알려졌습니다.",
        method: "매달 마지막 거래일과 첫 3거래일의 등락률을 나머지 거래일과 비교했습니다.",
        keywords: "월초 효과 월말 효과 월급날 주가 월 전환 효과",
    },
    Jinx {
        slug: "zodiac-year",
        title: "띠의 해 성적표",
        claim: "띠(12지)에 따라 그해 증시 성적이 다르다",
        sign: 1,
        unit: "한 해 등락률",
        group_label: "올해 띠의 해",
        rest_label: "나머지 해",
        origin: "새해마다 '청룡의 해에는 증시가…' 같은 덕담과 전망이 나옵니다. 띠는 12년마다 돌아오므로 1977년 이후 띠마다 4번 정도씩 성적이 쌓였습니다.",
        method: "코스피 연말 종가로 해마다 등락률을 구하고, 그해의 띠(입춘이 아닌 양력 연도 기준)별로 묶어 비교했습니다.",
        keywords: "띠의 해 증시 용띠 해 말띠 해 주가 12지",
    },
];

pub fn jinx(slug: &str) -> Option<&'static Jinx> {
    JINXES.iter().find(|j| j.slug == slug)
}

#[derive(Serialize, Clone, Debug)]
pub struct JinxResult {
    pub slug: &'static str,
    pub title: &'static str,
    /// Title with its topic particle: "월요일 효과는".
    pub title_topic: String,
    pub claim: &'static str,
    pub unit: &'static str,
    pub group_label: String,
    pub rest_label: &'static str,
    pub origin: &'static str,
    pub method: &'static str,
    pub keywords: &'static str,
    pub group: Stat,
    pub rest: Stat,
    pub t: f64,
    pub t_text: String,
    pub verdict: Verdict,
    pub summary: String,
    pub table: Table,
}

/// (year, month, last close of the month), complete months only.
fn month_ends(daily: &Series) -> Vec<(i32, u32, f64)> {
    let mut out: Vec<(i32, u32, f64)> = Vec::new();
    for (d, v) in daily {
        match out.last_mut() {
            Some(last) if last.0 == d.year() && last.1 == d.month() => last.2 = *v,
            _ => out.push((d.year(), d.month(), *v)),
        }
    }
    out
}

/// (year, month, percent change over the month).
fn monthly_returns(daily: &Series) -> Vec<(i32, u32, f64)> {
    let ends = month_ends(daily);
    let mut out: Vec<(i32, u32, f64)> = ends.windows(2).map(|w| (w[1].0, w[1].1, (w[1].2 / w[0].2 - 1.0) * 100.0)).collect();
    // The current month is not over yet.
    if let Some(last) = daily.last() {
        let next = last.0 + chrono::Duration::days(1);
        if next.month() == last.0.month() {
            out.pop();
        }
    }
    out
}

fn ret_row(r: &Ret) -> Vec<String> {
    vec![format!("{} ({})", r.date, weekday_ko(r.date.weekday())), pct(r.r, 2)]
}

pub fn weekday_ko(w: Weekday) -> &'static str {
    ["월", "화", "수", "목", "금", "토", "일"][w.num_days_from_monday() as usize]
}

const MONTH_HEADERS: [&str; 4] = ["월", "달 수", "평균 등락률", "오른 비율"];

fn month_table(months: &[(i32, u32, f64)], mark: u32) -> Table {
    let rows: Vec<Vec<String>> = (1..=12u32)
        .map(|m| {
            let s = stat(&months.iter().filter(|x| x.1 == m).map(|x| x.2).collect::<Vec<_>>());
            vec![format!("{m}월"), s.n.to_string(), s.mean_text, s.up_text]
        })
        .collect();
    Table { caption: "달별 코스피 성적".into(), headers: MONTH_HEADERS.to_vec(), rows, mark: vec![mark as usize - 1] }
}

fn split<T: Copy>(items: &[T], value: impl Fn(&T) -> f64, in_group: impl Fn(&T) -> bool) -> (Vec<f64>, Vec<f64>) {
    let mut g = Vec::new();
    let mut r = Vec::new();
    for it in items {
        if in_group(it) { g.push(value(it)) } else { r.push(value(it)) }
    }
    (g, r)
}

/// Year-over-year percent changes of year-end closes: (year, change).
fn yearly_returns(yearly: &Series) -> Vec<(i32, f64)> {
    yearly.windows(2).filter(|w| w[1].0.year() == w[0].0.year() + 1).map(|w| (w[1].0.year(), (w[1].1 / w[0].1 - 1.0) * 100.0)).collect()
}

pub fn evaluate(j: &Jinx, data: &Data, today: NaiveDate) -> JinxResult {
    let rets = &data.rets;
    let mut group_label = j.group_label.to_string();
    let (g, r, table): (Vec<f64>, Vec<f64>, Table) = match j.slug {
        "friday-13th" => {
            let hit = |x: &Ret| x.date.day() == 13 && x.date.weekday() == Weekday::Fri;
            let (g, r) = split(rets, |x| x.r, hit);
            let rows: Vec<Vec<String>> = rets.iter().filter(|x| hit(x)).rev().map(ret_row).collect();
            (g, r, Table { caption: "역대 13일의 금요일 코스피".into(), headers: vec!["날짜", "등락률"], rows, mark: vec![] })
        }
        "monday-effect" => {
            let (g, r) = split(rets, |x| x.r, |x| x.date.weekday() == Weekday::Mon);
            let rows = [Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri]
                .iter()
                .map(|w| {
                    let s = stat(&rets.iter().filter(|x| x.date.weekday() == *w).map(|x| x.r).collect::<Vec<_>>());
                    vec![format!("{}요일", weekday_ko(*w)), fmt_num(s.n as f64, 0), s.mean_text, s.up_text]
                })
                .collect();
            (
                g,
                r,
                Table {
                    caption: "요일별 코스피 성적".into(),
                    headers: vec!["요일", "거래일", "평균 등락률", "오른 비율"],
                    rows,
                    mark: vec![0],
                },
            )
        }
        "unlucky-four" => {
            let (g, r) = split(rets, |x| x.r, |x| matches!(x.date.day(), 4 | 14 | 24));
            let rows = (1..=31u32)
                .map(|d| {
                    let s = stat(&rets.iter().filter(|x| x.date.day() == d).map(|x| x.r).collect::<Vec<_>>());
                    vec![format!("{d}일"), fmt_num(s.n as f64, 0), s.mean_text, s.up_text]
                })
                .collect();
            (
                g,
                r,
                Table {
                    caption: "날짜(1~31일)별 코스피 성적".into(),
                    headers: vec!["날짜", "거래일", "평균 등락률", "오른 비율"],
                    rows,
                    mark: vec![3, 13, 23],
                },
            )
        }
        "october-crash" | "january-effect" => {
            let m = if j.slug == "october-crash" { 10 } else { 1 };
            let months = monthly_returns(&data.daily);
            let (g, r) = split(&months, |x| x.2, |x| x.1 == m);
            (g, r, month_table(&months, m))
        }
        "sell-in-may" => {
            let ends = month_ends(&data.daily);
            let close = |y: i32, m: u32| ends.iter().find(|e| e.0 == y && e.1 == m).map(|e| e.2);
            let mut g = Vec::new();
            let mut r = Vec::new();
            let mut rows = Vec::new();
            let years: Vec<i32> = ends.iter().map(|e| e.0).collect();
            for y in years.first().copied().unwrap_or(0)..=years.last().copied().unwrap_or(-1) {
                let (Some(apr), Some(oct)) = (close(y, 4), close(y, 10)) else { continue };
                // October must be finished before the half counts.
                if NaiveDate::from_ymd_opt(y, 11, 1).unwrap() > today {
                    continue;
                }
                let summer = (oct / apr - 1.0) * 100.0;
                g.push(summer);
                let winter =
                    close(y + 1, 4).filter(|_| NaiveDate::from_ymd_opt(y + 1, 5, 1).unwrap() <= today).map(|a| (a / oct - 1.0) * 100.0);
                if let Some(w) = winter {
                    r.push(w);
                }
                rows.push(vec![format!("{y}년"), pct(summer, 1), winter.map(|w| pct(w, 1)).unwrap_or_else(|| "-".into())]);
            }
            rows.reverse();
            (
                g,
                r,
                Table {
                    caption: "해마다 5~10월과 11~4월".into(),
                    headers: vec!["해", "5~10월", "그해 11월~다음 해 4월"],
                    rows,
                    mark: vec![],
                },
            )
        }
        "santa-rally" => {
            let closes = &data.daily;
            let mut g = Vec::new();
            let mut rows = Vec::new();
            let mut santa_starts = Vec::new();
            let years: Vec<i32> = closes.iter().map(|p| p.0.year()).collect();
            for y in years.first().copied().unwrap_or(0)..years.last().copied().unwrap_or(0) {
                let dec: Vec<usize> = (0..closes.len()).filter(|i| closes[*i].0.year() == y && closes[*i].0.month() == 12).collect();
                let jan: Vec<usize> = (0..closes.len()).filter(|i| closes[*i].0.year() == y + 1 && closes[*i].0.month() == 1).collect();
                if dec.len() < 6 || jan.len() < 2 {
                    continue;
                }
                let start = dec[dec.len() - 5] - 1;
                let end = jan[1];
                if end - start != 7 {
                    continue;
                }
                let v = (closes[end].1 / closes[start].1 - 1.0) * 100.0;
                santa_starts.push(start);
                g.push(v);
                rows.push(vec![format!("{}년 말~{}년 초", y, y + 1), pct(v, 2)]);
            }
            rows.reverse();
            let r: Vec<f64> = (0..closes.len().saturating_sub(7))
                .step_by(7)
                .filter(|i| !santa_starts.contains(i))
                .map(|i| (closes[i + 7].1 / closes[i].1 - 1.0) * 100.0)
                .collect();
            (g, r, Table { caption: "해마다 산타 랠리 7거래일".into(), headers: vec!["기간", "등락률"], rows, mark: vec![] })
        }
        "turn-of-month" => {
            // Position in month (1-based) and whether it is the last trading day.
            let mut flags = Vec::with_capacity(rets.len());
            let mut pos = 0;
            for (i, x) in rets.iter().enumerate() {
                pos = if i > 0 && rets[i - 1].date.month() == x.date.month() { pos + 1 } else { 1 };
                let last = rets.get(i + 1).map(|n| n.date.month() != x.date.month()).unwrap_or(false);
                flags.push((pos, last));
            }
            let mut g = Vec::new();
            let mut r = Vec::new();
            let mut buckets: [Vec<f64>; 5] = Default::default();
            for (x, (pos, last)) in rets.iter().zip(&flags) {
                let b = if *last {
                    0
                } else if *pos <= 3 {
                    *pos
                } else {
                    4
                };
                buckets[b].push(x.r);
                if b < 4 { g.push(x.r) } else { r.push(x.r) }
            }
            let names = ["월말 마지막 거래일", "월초 첫째 거래일", "월초 둘째 거래일", "월초 셋째 거래일", "그 밖의 날"];
            let rows = names
                .iter()
                .zip(buckets.iter())
                .map(|(n, b)| {
                    let s = stat(b);
                    vec![n.to_string(), fmt_num(s.n as f64, 0), s.mean_text, s.up_text]
                })
                .collect();
            (
                g,
                r,
                Table {
                    caption: "월말·월초 거래일별 성적".into(),
                    headers: vec!["구분", "거래일", "평균 등락률", "오른 비율"],
                    rows,
                    mark: vec![0, 1, 2, 3],
                },
            )
        }
        _ => {
            // zodiac-year
            let years = yearly_returns(&data.yearly);
            let animal = |y: i32| crate::birth::ganji(y).animal;
            let current = animal(today.year());
            group_label = format!("{current}띠 해");
            let (g, r) = split(&years, |x| x.1, |x| animal(x.0) == current);
            let mut ranked: Vec<(&str, Stat, Vec<i32>)> = (0..12)
                .map(|i| {
                    let a = crate::birth::ganji(2020 + i).animal;
                    let ys: Vec<&(i32, f64)> = years.iter().filter(|x| animal(x.0) == a).collect();
                    (a, stat(&ys.iter().map(|x| x.1).collect::<Vec<_>>()), ys.iter().map(|x| x.0).collect())
                })
                .collect();
            ranked.sort_by(|a, b| b.1.mean.total_cmp(&a.1.mean));
            let mark = ranked.iter().position(|x| x.0 == current).into_iter().collect();
            let rows = ranked
                .iter()
                .enumerate()
                .map(|(i, (a, s, ys))| {
                    let list = ys.iter().map(|y| y.to_string()).collect::<Vec<_>>().join(", ");
                    vec![format!("{}위 {a}띠", i + 1), list, s.mean_text.clone(), format!("{}/{}", (s.up * s.n as f64).round(), s.n)]
                })
                .collect();
            (
                g,
                r,
                Table {
                    caption: "띠별 코스피 연간 성적 (평균 높은 순)".into(),
                    headers: vec!["띠", "해", "평균 등락률", "오른 해"],
                    rows,
                    mark,
                },
            )
        }
    };
    let group = stat(&g);
    let rest = stat(&r);
    let t = welch_t(&group, &rest);
    // Twelve buckets of four years each cannot say anything.
    let verdict = if j.slug == "zodiac-year" { verdict(t, j.sign, 0) } else { verdict(t, j.sign, group.n) };
    let summary = if group.n == 0 {
        String::new()
    } else {
        format!(
            "{} {}번의 평균 {}은 {}로, {}({}번) 평균 {}보다 {}습니다. 오른 비율은 {} 대 {}입니다.",
            group_label,
            fmt_num(group.n as f64, 0),
            j.unit,
            group.mean_text,
            j.rest_label,
            fmt_num(rest.n as f64, 0),
            rest.mean_text,
            if group.mean >= rest.mean { "높았" } else { "낮았" },
            group.up_text,
            rest.up_text
        )
    };
    JinxResult {
        slug: j.slug,
        title: j.title,
        title_topic: crate::fx::josa(j.title, "은", "는"),
        claim: j.claim,
        unit: j.unit,
        group_label,
        rest_label: j.rest_label,
        origin: j.origin,
        method: j.method,
        keywords: j.keywords,
        group,
        rest,
        t,
        t_text: fmt_num(t, 2),
        verdict,
        summary,
        table,
    }
}

pub fn evaluate_all(data: &Data, today: NaiveDate) -> Vec<JinxResult> {
    JINXES.iter().map(|j| evaluate(j, data, today)).collect()
}

/// "12-06" for a month and day.
pub fn day_slug(m: u32, d: u32) -> String {
    format!("{m:02}-{d:02}")
}

/// Month and day from "12-06" (February 29 allowed).
pub fn parse_day(slug: &str) -> Option<(u32, u32)> {
    let (m, d) = slug.split_once('-')?;
    if m.len() != 2 || d.len() != 2 {
        return None;
    }
    let (m, d) = (m.parse().ok()?, d.parse().ok()?);
    NaiveDate::from_ymd_opt(2000, m, d).map(|_| (m, d))
}

/// Every calendar day, January 1 to December 31 (with February 29).
pub fn all_days() -> Vec<(u32, u32)> {
    let mut d = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
    let mut out = Vec::new();
    while d.year() == 2000 {
        out.push((d.month(), d.day()));
        d = d.succ_opt().unwrap();
    }
    out
}

#[derive(Serialize, Clone, Debug)]
pub struct DayRank {
    pub slug: String,
    pub label: String,
    pub stat: Stat,
}

/// Calendar days with enough years, best average first.
pub fn day_ranking(data: &Data) -> Vec<DayRank> {
    let mut by_day: std::collections::HashMap<(u32, u32), Vec<f64>> = std::collections::HashMap::new();
    for x in &data.rets {
        by_day.entry((x.date.month(), x.date.day())).or_default().push(x.r);
    }
    let mut out: Vec<DayRank> = by_day
        .into_iter()
        .filter(|(_, v)| v.len() >= MIN_DAY_SAMPLES)
        .map(|((m, d), v)| DayRank { slug: day_slug(m, d), label: format!("{m}월 {d}일"), stat: stat(&v) })
        .collect();
    out.sort_by(|a, b| b.stat.mean.total_cmp(&a.stat.mean).then(a.slug.cmp(&b.slug)));
    out
}

#[derive(Serialize, Clone, Debug)]
pub struct DayRow {
    pub year: i32,
    pub weekday: &'static str,
    pub change: String,
    pub dir: &'static str,
}

#[derive(Serialize, Clone, Debug)]
pub struct DayReport {
    pub slug: String,
    pub label: String,
    pub month: u32,
    pub day: u32,
    pub stat: Stat,
    pub up_count: usize,
    pub rows: Vec<DayRow>,
    pub best: Option<DayRow>,
    pub worst: Option<DayRow>,
    /// 1 = luckiest calendar day.
    pub rank: Option<usize>,
    pub ranked: usize,
    pub luck: &'static str,
    /// Jinxes that can fall on this date.
    pub tags: Vec<(&'static str, &'static str)>,
    pub prev: String,
    pub next: String,
    pub prev_label: String,
    pub next_label: String,
}

pub fn day_report(data: &Data, ranking: &[DayRank], m: u32, d: u32) -> DayReport {
    let hits: Vec<&Ret> = data.rets.iter().filter(|x| x.date.month() == m && x.date.day() == d).collect();
    let row = |x: &Ret| DayRow { year: x.date.year(), weekday: weekday_ko(x.date.weekday()), change: pct(x.r, 2), dir: dir(x.r) };
    let s = stat(&hits.iter().map(|x| x.r).collect::<Vec<_>>());
    let slug = day_slug(m, d);
    let rank = ranking.iter().position(|r| r.slug == slug).map(|i| i + 1);
    let luck = match rank {
        Some(r) if r * 10 <= ranking.len() => "운수 대통한 날",
        Some(r) if r * 3 <= ranking.len() => "운이 좋은 편인 날",
        Some(r) if r * 10 > ranking.len() * 9 => "언럭키 스트라이크 데이",
        Some(r) if r * 3 > ranking.len() * 2 => "운이 나쁜 편인 날",
        Some(_) => "평범한 날",
        None => "기록이 적은 날",
    };
    let mut tags = Vec::new();
    if d == 13 {
        tags.push(("friday-13th", "13일의 금요일"));
    }
    if matches!(d, 4 | 14 | 24) {
        tags.push(("unlucky-four", "숫자 4의 저주"));
    }
    if m == 10 {
        tags.push(("october-crash", "10월 폭락설"));
    }
    if m == 1 {
        tags.push(("january-effect", "1월 효과"));
    }
    if (m == 12 && d >= 22) || (m == 1 && d <= 4) {
        tags.push(("santa-rally", "산타 랠리"));
    }
    if d <= 3 || d >= 28 {
        tags.push(("turn-of-month", "월말·월초 효과"));
    }
    if (5..=10).contains(&m) {
        tags.push(("sell-in-may", "5월에 팔고 떠나라"));
    }
    let here = NaiveDate::from_ymd_opt(2000, m, d).unwrap();
    let (p, n) = (
        here.pred_opt().filter(|x| x.year() == 2000).unwrap_or(NaiveDate::from_ymd_opt(2000, 12, 31).unwrap()),
        here.succ_opt().filter(|x| x.year() == 2000).unwrap_or(NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()),
    );
    DayReport {
        slug,
        label: format!("{m}월 {d}일"),
        month: m,
        day: d,
        up_count: hits.iter().filter(|x| x.r > 0.0).count(),
        rows: hits.iter().rev().map(|x| row(x)).collect(),
        best: hits.iter().max_by(|a, b| a.r.total_cmp(&b.r)).map(|x| row(x)),
        worst: hits.iter().min_by(|a, b| a.r.total_cmp(&b.r)).map(|x| row(x)),
        stat: s,
        rank,
        ranked: ranking.len(),
        luck,
        tags,
        prev: day_slug(p.month(), p.day()),
        next: day_slug(n.month(), n.day()),
        prev_label: format!("{}월 {}일", p.month(), p.day()),
        next_label: format!("{}월 {}일", n.month(), n.day()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// Weekday closes 1995-2026 that drop on Mondays and rise otherwise,
    /// plus a positive drift in January.
    fn data() -> Data {
        let mut daily = Vec::new();
        let mut v = 1000.0;
        let mut day = d(1995, 1, 3);
        while day <= d(2026, 11, 30) {
            // Weekdays except New Year's Day, like KRX.
            if day.weekday().num_days_from_monday() < 5 && day.ordinal() != 1 {
                let mut r = if day.weekday() == Weekday::Mon { -0.6 } else { 0.2 };
                r += ((day.ordinal() * 7919) % 13) as f64 / 10.0 - 0.6;
                if day.month() == 1 {
                    r += 0.3;
                }
                v *= 1.0 + r / 100.0;
                daily.push((day, v));
            }
            day = day.succ_opt().unwrap();
        }
        let yearly = (1976..=2025).map(|y| (d(y, 1, 1), 100.0 + (y - 1976) as f64 * 10.0 + if y % 2 == 0 { 20.0 } else { 0.0 })).collect();
        Data::new(daily, yearly)
    }

    #[test]
    fn stats_and_t() {
        let a = stat(&[1.0, 2.0, 3.0]);
        assert_eq!((a.n, a.mean, a.sd), (3, 2.0, 1.0));
        assert_eq!(a.up_text, "100.0%");
        assert_eq!(stat(&[]).mean_text, "-");
        let b = stat(&[-1.0, -2.0, -3.0]);
        assert!(welch_t(&a, &b) > 4.0);
        assert_eq!(pct(0.0004, 2), "0.00%");
        assert_eq!(pct(-1.234, 2), "-1.23%");
    }

    #[test]
    fn verdicts() {
        assert_eq!(verdict(-2.5, -1, 100).key, "fact");
        assert_eq!(verdict(-1.5, -1, 100).key, "lean");
        assert_eq!(verdict(0.3, -1, 100).key, "myth");
        assert_eq!(verdict(2.5, -1, 100).key, "reverse");
        assert_eq!(verdict(-5.0, -1, 5).key, "unknown");
    }

    #[test]
    fn every_jinx_evaluates() {
        let data = data();
        let today = d(2026, 12, 6);
        let all = evaluate_all(&data, today);
        assert_eq!(all.len(), JINXES.len());
        for r in &all {
            assert!(r.group.n > 0, "{}", r.slug);
            assert!(r.rest.n > 0, "{}", r.slug);
            assert!(!r.table.rows.is_empty(), "{}", r.slug);
            assert!(!r.summary.is_empty());
        }
        let get = |s: &str| all.iter().find(|r| r.slug == s).unwrap();
        // Mondays were built to fall.
        assert_eq!(get("monday-effect").verdict.key, "fact");
        assert_eq!(get("monday-effect").table.rows.len(), 5);
        assert_eq!(get("unlucky-four").table.rows.len(), 31);
        assert_eq!(get("january-effect").table.rows.len(), 12);
        assert_eq!(get("zodiac-year").verdict.key, "unknown");
        assert_eq!(get("zodiac-year").group_label, "말띠 해");
        assert_eq!(get("zodiac-year").table.rows.len(), 12);
        // 1995..2025 santa windows; 2026 sell-in-may half is complete.
        assert_eq!(get("santa-rally").group.n, 31);
        assert_eq!(get("sell-in-may").group.n, 32);
        assert_eq!(get("sell-in-may").rest.n, 31);
        // Friday 13ths are listed newest first.
        let f13 = &get("friday-13th").table.rows;
        assert!(f13[0][0].starts_with("2026-11-13"));
    }

    #[test]
    fn days() {
        assert_eq!(parse_day("12-06"), Some((12, 6)));
        assert_eq!(parse_day("02-29"), Some((2, 29)));
        assert_eq!(parse_day("02-30"), None);
        assert_eq!(parse_day("2-6"), None);
        assert_eq!(all_days().len(), 366);
        let data = data();
        let ranking = day_ranking(&data);
        assert!(ranking.len() > 300);
        assert!(ranking.windows(2).all(|w| w[0].stat.mean >= w[1].stat.mean));
        let r = day_report(&data, &ranking, 12, 6);
        assert!(r.stat.n >= 20 && r.rank.is_some());
        assert_eq!(r.rows.len(), r.stat.n);
        assert!(r.rows[0].year > r.rows[1].year);
        assert_eq!((r.prev.as_str(), r.next.as_str()), ("12-05", "12-07"));
        let r = day_report(&data, &ranking, 1, 1);
        assert_eq!((r.prev.as_str(), r.stat.n), ("12-31", 0));
        assert_eq!(r.luck, "기록이 적은 날");
        assert!(day_report(&data, &ranking, 10, 24).tags.iter().any(|t| t.0 == "unlucky-four"));
    }
}
