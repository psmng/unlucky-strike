//! World figures of `jobs::world`: the economies the BIS covers, the metric
//! names, and where a value stands in its own history.
//!
//! - `reer_<area>`: real effective exchange rate, broad basket, monthly,
//!   2020 = 100 (BIS WS_EER). Up = the currency buys more abroad.
//! - `pr_<area>`: central bank policy rate, percent, on the days it changed
//!   plus the latest day (BIS WS_CBPOL).
//! - `cot_<slug>`: net futures position of non-commercial traders, in
//!   contracts (CFTC Commitments of Traders, legacy futures-only).
//! - `hpr_<area>`, `hpn_<area>`: real (CPI-deflated) and nominal house price
//!   index, quarterly, 2010 = 100 (BIS WS_SPP). Dated the first day of the
//!   quarter, like all quarterly series here.
//! - `hhd_<area>`: household debt in percent of GDP, quarterly (BIS WS_TC).

use chrono::{Datelike, NaiveDate};

pub type Series = Vec<(NaiveDate, f64)>;

pub struct Area {
    /// BIS reference area: ISO 3166 code, XM for the euro area.
    pub code: &'static str,
    pub country: &'static str,
    pub currency: &'static str,
}

const fn a(code: &'static str, country: &'static str, currency: &'static str) -> Area {
    Area { code, country, currency }
}

/// The 64 economies of the broad index, in the order of their codes.
pub static AREAS: &[Area] = &[
    a("AE", "아랍에미리트", "디르함"),
    a("AR", "아르헨티나", "페소"),
    a("AT", "오스트리아", "유로"),
    a("AU", "호주", "달러"),
    a("BA", "보스니아 헤르체고비나", "마르카"),
    a("BE", "벨기에", "유로"),
    a("BG", "불가리아", "유로"),
    a("BR", "브라질", "헤알"),
    a("CA", "캐나다", "달러"),
    a("CH", "스위스", "프랑"),
    a("CL", "칠레", "페소"),
    a("CN", "중국", "위안"),
    a("CO", "콜롬비아", "페소"),
    a("CY", "키프로스", "유로"),
    a("CZ", "체코", "코루나"),
    a("DE", "독일", "유로"),
    a("DK", "덴마크", "크로네"),
    a("DZ", "알제리", "디나르"),
    a("EE", "에스토니아", "유로"),
    a("ES", "스페인", "유로"),
    a("FI", "핀란드", "유로"),
    a("FR", "프랑스", "유로"),
    a("GB", "영국", "파운드"),
    a("GR", "그리스", "유로"),
    a("HK", "홍콩", "달러"),
    a("HR", "크로아티아", "유로"),
    a("HU", "헝가리", "포린트"),
    a("ID", "인도네시아", "루피아"),
    a("IE", "아일랜드", "유로"),
    a("IL", "이스라엘", "셰켈"),
    a("IN", "인도", "루피"),
    a("IS", "아이슬란드", "크로나"),
    a("IT", "이탈리아", "유로"),
    a("JP", "일본", "엔"),
    a("KR", "한국", "원"),
    a("LT", "리투아니아", "유로"),
    a("LU", "룩셈부르크", "유로"),
    a("LV", "라트비아", "유로"),
    a("MA", "모로코", "디르함"),
    a("MK", "북마케도니아", "데나르"),
    a("MT", "몰타", "유로"),
    a("MX", "멕시코", "페소"),
    a("MY", "말레이시아", "링깃"),
    a("NL", "네덜란드", "유로"),
    a("NO", "노르웨이", "크로네"),
    a("NZ", "뉴질랜드", "달러"),
    a("PE", "페루", "솔"),
    a("PH", "필리핀", "페소"),
    a("PL", "폴란드", "즈워티"),
    a("PT", "포르투갈", "유로"),
    a("RO", "루마니아", "레우"),
    a("RS", "세르비아", "디나르"),
    a("RU", "러시아", "루블"),
    a("SA", "사우디아라비아", "리얄"),
    a("SE", "스웨덴", "크로나"),
    a("SG", "싱가포르", "달러"),
    a("SI", "슬로베니아", "유로"),
    a("SK", "슬로바키아", "유로"),
    a("TH", "태국", "바트"),
    a("TR", "튀르키예", "리라"),
    a("TW", "대만", "달러"),
    a("US", "미국", "달러"),
    a("XM", "유로존", "유로"),
    a("ZA", "남아프리카공화국", "랜드"),
];

pub fn area(code: &str) -> Option<&'static Area> {
    AREAS.iter().find(|a| a.code == code)
}

/// BIS area whose figures describe a currency of `fx::CURRENCIES`. None for
/// VND and MNT, which the BIS does not cover.
pub fn area_of(slug: &str) -> Option<&'static Area> {
    if slug == "eur" {
        return area("XM");
    }
    // ISO 4217 codes start with the country code.
    area(&slug.get(..2)?.to_ascii_uppercase())
}

/// Currency areas on the site whose central bank rate the BIS publishes.
/// Korea and the US come from their own sources (`ir_base`, `us_fed_upper`).
/// With the central bank, which the BIS asks to name next to it.
pub const POLICY_AREAS: &[(&str, &str)] = &[
    ("AU", "호주준비은행"),
    ("CA", "캐나다은행"),
    ("CH", "스위스국립은행"),
    ("CN", "중국인민은행"),
    ("GB", "영란은행"),
    ("HK", "홍콩금융관리국"),
    ("ID", "인도네시아은행"),
    ("IN", "인도준비은행"),
    ("JP", "일본은행"),
    ("MY", "말레이시아중앙은행"),
    ("NZ", "뉴질랜드준비은행"),
    ("PH", "필리핀중앙은행"),
    ("RU", "러시아중앙은행"),
    ("SE", "스웨덴중앙은행"),
    ("TH", "태국은행"),
    ("XM", "유럽중앙은행"),
];

/// Economies without a house price series.
const NO_HOUSE_PRICES: &[&str] = &["AE", "AR", "BA", "DZ", "SA", "TW", "XM"];
/// Economies with a household debt ratio. The euro area is left out: its
/// members are there one by one.
/// With the national sources of the ratio, which the BIS asks to name.
pub const DEBT_AREAS: &[(&str, &str)] = &[
    ("AR", "아르헨티나중앙은행"),
    ("AT", "오스트리아중앙은행"),
    ("AU", "호주통계청, 호주준비은행"),
    ("BE", "벨기에중앙은행"),
    ("BR", "브라질중앙은행"),
    ("CA", "캐나다통계청"),
    ("CH", "스위스국립은행"),
    ("CL", "칠레중앙은행"),
    ("CN", "중국인민은행, IMF"),
    ("CO", "콜롬비아중앙은행"),
    ("CZ", "체코중앙은행"),
    ("DE", "독일연방은행"),
    ("DK", "덴마크중앙은행, 덴마크통계청"),
    ("ES", "스페인중앙은행"),
    ("FI", "핀란드통계청"),
    ("FR", "프랑스중앙은행"),
    ("GB", "영국통계청"),
    ("GR", "그리스중앙은행"),
    ("HK", "홍콩금융관리국"),
    ("HU", "헝가리중앙은행"),
    ("ID", "인도네시아통계청"),
    ("IE", "아일랜드중앙은행"),
    ("IL", "이스라엘중앙은행"),
    ("IN", "인도준비은행"),
    ("IT", "이탈리아중앙은행"),
    ("JP", "일본은행"),
    ("KR", "한국은행"),
    ("LU", "룩셈부르크중앙은행"),
    ("MX", "멕시코중앙은행"),
    ("MY", "말레이시아중앙은행, 말레이시아통계청"),
    ("NL", "유럽중앙은행"),
    ("NO", "노르웨이통계청"),
    ("NZ", "뉴질랜드준비은행, 뉴질랜드통계청"),
    ("PL", "폴란드중앙은행"),
    ("PT", "포르투갈중앙은행"),
    ("RU", "러시아중앙은행"),
    ("SA", "사우디중앙은행"),
    ("SE", "스웨덴통계청"),
    ("SG", "싱가포르통화청"),
    ("TH", "태국은행, IMF"),
    ("TR", "튀르키예중앙은행"),
    ("US", "연방준비제도, 뉴욕 연방준비은행"),
    ("ZA", "남아프리카공화국준비은행"),
];

/// The 57 countries with a house price series.
pub fn house_price_areas() -> impl Iterator<Item = &'static Area> {
    AREAS.iter().filter(|a| !NO_HOUSE_PRICES.contains(&a.code))
}

/// (currency slug, CFTC contract market code) of the futures on the site.
/// The dollar one is the ICE U.S. Dollar Index, the others trade on the CME
/// against the dollar.
pub const FUTURES: &[(&str, &str)] = &[
    ("jpy", "097741"),
    ("eur", "099741"),
    ("gbp", "096742"),
    ("cad", "090741"),
    ("chf", "092741"),
    ("aud", "232741"),
    ("nzd", "112741"),
    ("usd", "098662"),
];

pub fn reer_metric(area: &str) -> String {
    format!("reer_{}", area.to_ascii_lowercase())
}

pub fn real_house_metric(area: &str) -> String {
    format!("hpr_{}", area.to_ascii_lowercase())
}

pub fn nominal_house_metric(area: &str) -> String {
    format!("hpn_{}", area.to_ascii_lowercase())
}

pub fn debt_metric(area: &str) -> String {
    format!("hhd_{}", area.to_ascii_lowercase())
}

/// Source of a policy rate that comes through the BIS.
pub fn central_bank(area: &str) -> Option<&'static str> {
    POLICY_AREAS.iter().find(|a| a.0 == area).map(|a| a.1)
}

/// Stored policy rate of an area, if there is one.
pub fn policy_metric(area: &str) -> Option<String> {
    match area {
        "KR" => Some("ir_base".into()),
        "US" => Some("us_fed_upper".into()),
        _ => central_bank(area).map(|_| format!("pr_{}", area.to_ascii_lowercase())),
    }
}

pub fn futures_metric(slug: &str) -> Option<String> {
    FUTURES.iter().any(|f| f.0 == slug).then(|| format!("cot_{slug}"))
}

/// Where the latest value of a series stands among all its values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub date: NaiveDate,
    pub value: f64,
    /// First day of the history it is compared with.
    pub since: NaiveDate,
    pub count: usize,
    /// 1 = the lowest of all.
    pub from_low: usize,
    /// 1 = the highest of all.
    pub from_high: usize,
    pub average: f64,
    pub low: (NaiveDate, f64),
    pub high: (NaiveDate, f64),
}

/// Fewer values than this say nothing about "its history".
const MIN_HISTORY: usize = 60;

pub fn position(series: &Series) -> Option<Position> {
    let (&(since, _), &(date, value)) = (series.first()?, series.last()?);
    if series.len() < MIN_HISTORY {
        return None;
    }
    // The latest of equal extremes.
    let pick = |better: fn(f64, f64) -> bool| series.iter().copied().reduce(|best, p| if better(best.1, p.1) { best } else { p });
    Some(Position {
        date,
        value,
        since,
        count: series.len(),
        from_low: series.iter().filter(|p| p.1 < value).count() + 1,
        from_high: series.iter().filter(|p| p.1 > value).count() + 1,
        average: series.iter().map(|p| p.1).sum::<f64>() / series.len() as f64,
        low: pick(|a, b| a < b)?,
        high: pick(|a, b| a > b)?,
    })
}

impl Position {
    /// Share of the history below the value: 0 = record low, 100 = record high.
    pub fn percentile(&self) -> f64 {
        (self.from_low - 1) as f64 / (self.count - 1).max(1) as f64 * 100.0
    }

    /// "하위 3%", "상위 4%": the nearer end, at least 1%.
    pub fn text(&self) -> String {
        let (word, rank) = if self.from_low <= self.from_high { ("하위", self.from_low) } else { ("상위", self.from_high) };
        format!("{word} {:.0}%", (rank as f64 / self.count as f64 * 100.0).round().max(1.0))
    }

    /// Plain word for the level against its own history.
    pub fn level(&self) -> &'static str {
        match self.percentile() {
            p if p <= 10.0 => "매우 낮은 편",
            p if p <= 30.0 => "낮은 편",
            p if p < 70.0 => "중간 수준",
            p if p < 90.0 => "높은 편",
            _ => "매우 높은 편",
        }
    }

    /// Percent above (+) or below (-) the average of the history.
    pub fn gap_from_average(&self) -> f64 {
        (self.value / self.average - 1.0) * 100.0
    }
}

/// Value of exactly this month (or quarter, by its first month).
pub fn value_at(series: &Series, date: NaiveDate) -> Option<f64> {
    series.iter().rev().find(|p| p.0 == date).map(|p| p.1)
}

/// The same month `years` before.
pub fn years_before(date: NaiveDate, years: i32) -> Option<NaiveDate> {
    date.with_year(date.year() - years)
}

/// Percent change at `date` against the same month `years` before.
pub fn change_at(series: &Series, date: NaiveDate, years: i32) -> Option<f64> {
    let (now, then) = (value_at(series, date)?, value_at(series, years_before(date, years)?)?);
    (then > 0.0).then(|| (now / then - 1.0) * 100.0)
}

/// [`change_at`] the latest month.
pub fn change_over_years(series: &Series, years: i32) -> Option<f64> {
    change_at(series, series.last()?.0, years)
}

/// The newest date that at least nine in ten of the series have reached:
/// countries report at different speeds, and a ranking must compare the same
/// quarter.
pub fn common_date<'a>(series: impl Iterator<Item = &'a Series>) -> Option<NaiveDate> {
    let mut last: Vec<NaiveDate> = series.filter_map(|s| s.last()).map(|p| p.0).collect();
    last.sort_unstable();
    last.get(last.len() / 10).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `values`, one a month from 1994-01.
    fn monthly(values: impl IntoIterator<Item = f64>) -> Series {
        let day = |i: usize| NaiveDate::from_ymd_opt(1994 + (i / 12) as i32, (i % 12) as u32 + 1, 1).unwrap();
        values.into_iter().enumerate().map(|(i, v)| (day(i), v)).collect()
    }

    #[test]
    fn areas_are_unique_and_cover_the_currencies() {
        assert_eq!(AREAS.len(), 64);
        assert!(AREAS.windows(2).all(|w| w[0].code < w[1].code), "sorted, so no code is there twice");
        let country = |slug| area_of(slug).map(|a| a.country);
        assert_eq!((country("eur"), country("usd"), country("chf")), (Some("유로존"), Some("미국"), Some("스위스")));
        let without: Vec<&str> = crate::fx::CURRENCIES.iter().map(|c| c.slug).filter(|s| area_of(s).is_none()).collect();
        assert_eq!(without, ["vnd", "mnt"]);
        for (code, _) in POLICY_AREAS {
            assert!(crate::fx::CURRENCIES.iter().filter_map(|c| area_of(c.slug)).any(|a| a.code == *code), "{code}");
        }
        assert!(FUTURES.iter().all(|f| crate::fx::currency(f.0).is_some()));
    }

    #[test]
    fn ranks_wait_for_most_countries() {
        let q = |m| NaiveDate::from_ymd_opt(2026, m, 1).unwrap();
        let series = |lates: usize, total: usize| -> Vec<Series> {
            (0..total).map(|i| if i < lates { vec![(q(4), 1.0)] } else { vec![(q(4), 1.0), (q(7), 1.0)] }).collect()
        };
        assert_eq!(common_date(series(28, 57).iter()), Some(q(4)));
        assert_eq!(common_date(series(6, 57).iter()), Some(q(4)));
        assert_eq!(common_date(series(5, 57).iter()), Some(q(7)));
        assert_eq!(common_date([].iter()), None);
    }

    #[test]
    fn housing_areas() {
        assert_eq!(house_price_areas().count(), 57);
        assert_eq!(DEBT_AREAS.len(), 43);
        assert!(DEBT_AREAS.iter().map(|a| &a.0).chain(NO_HOUSE_PRICES).all(|c| area(c).is_some()));
    }

    #[test]
    fn metric_names() {
        assert_eq!(reer_metric("KR"), "reer_kr");
        assert_eq!(policy_metric("KR").as_deref(), Some("ir_base"));
        assert_eq!(policy_metric("US").as_deref(), Some("us_fed_upper"));
        assert_eq!(policy_metric("JP").as_deref(), Some("pr_jp"));
        assert_eq!(policy_metric("SG"), None, "the MAS has no policy rate");
        assert_eq!((futures_metric("jpy").as_deref(), futures_metric("thb")), (Some("cot_jpy"), None));
    }

    #[test]
    fn position_in_history() {
        // 1..=99 and then the latest value.
        let at = |last: f64| position(&monthly((1..=99).map(f64::from).chain([last]))).unwrap();
        let low = at(2.5);
        assert_eq!((low.count, low.from_low, low.from_high), (100, 3, 98));
        assert_eq!((low.text().as_str(), low.level()), ("하위 3%", "매우 낮은 편"));
        assert_eq!((low.low.1, low.high.1), (1.0, 99.0));
        assert_eq!((at(0.5).text().as_str(), at(0.5).percentile()), ("하위 1%", 0.0));
        assert_eq!((at(100.0).text().as_str(), at(100.0).percentile()), ("상위 1%", 100.0));
        assert_eq!(at(25.5).level(), "낮은 편");
        assert_eq!(at(50.5).level(), "중간 수준");
        assert_eq!(at(80.5).level(), "높은 편");
        assert_eq!((at(95.5).text().as_str(), at(95.5).level()), ("상위 5%", "매우 높은 편"));
        assert_eq!(position(&monthly([1.0; 59])), None, "too short to compare");
        let flat = position(&monthly([5.0; 60])).unwrap();
        assert_eq!(flat.low.0, flat.date, "of equal values, the latest");
        assert_eq!(flat.gap_from_average(), 0.0);
    }

    #[test]
    fn change_against_the_same_month() {
        let s = monthly((0..=24).map(|i| 100.0 + f64::from(i)));
        assert!((change_over_years(&s, 1).unwrap() - (124.0 / 112.0 - 1.0) * 100.0).abs() < 1e-9);
        assert!((change_over_years(&s, 2).unwrap() - 24.0).abs() < 1e-9);
        assert_eq!(change_over_years(&s, 3), None);
        assert!((change_at(&s, s[12].0, 1).unwrap() - 12.0).abs() < 1e-9);
    }
}
