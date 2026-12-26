//! Exchange rates: the currencies the site covers and the figures the rate
//! pages show, computed from stored observations
//! (`projects_macroobservation`, metric `fx_<slug>`). Most are the daily rates
//! of the Export-Import Bank of Korea. Of the six it does not quote, five are
//! worked out from the Bank of Italy's daily rates per euro, and the rouble is
//! the weekly customs rate of the Korea Customs Service.

use chrono::{Duration, NaiveDate};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quote {
    /// 매매기준율 of the day under this `cur_unit` in the list of 한국수출입은행.
    Daily(&'static str),
    /// This site's own figure from the daily rates per euro of Banca d'Italia:
    /// won per euro divided by this currency per euro.
    PerEuro,
    /// 관세청 weekly rate: the average of the week before, from each Sunday.
    Weekly,
}

#[derive(Debug)]
pub struct Currency {
    /// ISO 4217 code.
    pub code: &'static str,
    /// Lowercase code, used in the URL and the metric name.
    pub slug: &'static str,
    /// Full Korean name, e.g. "일본 엔".
    pub name: &'static str,
    /// Name people search with, e.g. "엔화" (as in "엔화 환율").
    pub label: &'static str,
    /// Country or area, e.g. "일본" (as in "일본 환율").
    pub country: &'static str,
    /// Some currencies are shown per 100 units (JPY, VND, IDR).
    pub unit: u32,
    pub quote: Quote,
    /// Unit as written after an amount, e.g. "엔" in "1만엔".
    pub unit_name: &'static str,
    /// Decimal places when showing an amount in this currency.
    pub decimals: usize,
    /// Amounts for the quick conversion table; each also gets its own page
    /// (`/projects/exchange-rate/<slug>/<amount>/`, "1만엔 얼마").
    pub amounts: &'static [u64],
}

const fn c(
    code: &'static str,
    slug: &'static str,
    name: &'static str,
    label: &'static str,
    country: &'static str,
    unit: u32,
    quote: Quote,
    unit_name: &'static str,
    decimals: usize,
    amounts: &'static [u64],
) -> Currency {
    Currency { code, slug, name, label, country, unit, quote, unit_name, decimals, amounts }
}

const SMALL: &[u64] = &[1, 10, 50, 100, 500, 1000, 10000];
const MID: &[u64] = &[100, 500, 1000, 5000, 10000, 50000];
const LARGE: &[u64] = &[10000, 50000, 100000, 500000, 1000000, 10000000];

use Quote::{Daily, PerEuro, Weekly};

/// Order = order on the hub page (search demand first).
pub static CURRENCIES: &[Currency] = &[
    c("USD", "usd", "미국 달러", "달러", "미국", 1, Daily("USD"), "달러", 2, SMALL),
    c("JPY", "jpy", "일본 엔", "엔화", "일본", 100, Daily("JPY(100)"), "엔", 0, &[100, 1000, 5000, 10000, 50000, 100000, 1000000]),
    c("EUR", "eur", "유로", "유로", "유럽", 1, Daily("EUR"), "유로", 2, SMALL),
    c("CNY", "cny", "중국 위안", "위안화", "중국", 1, Daily("CNH"), "위안", 2, SMALL),
    c("VND", "vnd", "베트남 동", "베트남 동", "베트남", 100, PerEuro, "동", 0, LARGE),
    c("THB", "thb", "태국 바트", "바트", "태국", 1, Daily("THB"), "바트", 2, MID),
    c("TWD", "twd", "대만 달러", "대만 달러", "대만", 1, PerEuro, "대만달러", 0, MID),
    c("PHP", "php", "필리핀 페소", "페소", "필리핀", 1, PerEuro, "페소", 2, MID),
    c("AUD", "aud", "호주 달러", "호주 달러", "호주", 1, Daily("AUD"), "호주달러", 2, SMALL),
    c("GBP", "gbp", "영국 파운드", "파운드", "영국", 1, Daily("GBP"), "파운드", 2, SMALL),
    c("HKD", "hkd", "홍콩 달러", "홍콩 달러", "홍콩", 1, Daily("HKD"), "홍콩달러", 2, SMALL),
    c("SGD", "sgd", "싱가포르 달러", "싱가포르 달러", "싱가포르", 1, Daily("SGD"), "싱가포르달러", 2, SMALL),
    c("CAD", "cad", "캐나다 달러", "캐나다 달러", "캐나다", 1, Daily("CAD"), "캐나다달러", 2, SMALL),
    c("NZD", "nzd", "뉴질랜드 달러", "뉴질랜드 달러", "뉴질랜드", 1, Daily("NZD"), "뉴질랜드달러", 2, SMALL),
    c("CHF", "chf", "스위스 프랑", "스위스 프랑", "스위스", 1, Daily("CHF"), "스위스프랑", 2, SMALL),
    c("IDR", "idr", "인도네시아 루피아", "루피아", "인도네시아", 100, Daily("IDR(100)"), "루피아", 0, LARGE),
    c("MYR", "myr", "말레이시아 링깃", "링깃", "말레이시아", 1, Daily("MYR"), "링깃", 2, SMALL),
    c("INR", "inr", "인도 루피", "루피", "인도", 1, PerEuro, "루피", 0, MID),
    c("MNT", "mnt", "몽골 투그릭", "투그릭", "몽골", 1, PerEuro, "투그릭", 0, LARGE),
    c("AED", "aed", "아랍에미리트 디르함", "디르함", "두바이", 1, Daily("AED"), "디르함", 2, SMALL),
    c("SEK", "sek", "스웨덴 크로나", "크로나", "스웨덴", 1, Daily("SEK"), "크로나", 2, SMALL),
    c("RUB", "rub", "러시아 루블", "루블", "러시아", 1, Weekly, "루블", 0, MID),
];

/// Amounts with their own search demand ("500달러 환율", "1만엔 얼마", "100만동 한국돈").
/// Only these amount pages are indexed and listed in the sitemap; the other amount
/// pages stay live (linked from the currency pages) but are `noindex, follow`, so the
/// site does not show search engines ~150 near-identical template pages.
/// cny/10 and thb/500 were added after they drew 911 and 401 Search Console
/// impressions in 28 days while noindex (2026-12).
const INDEXED_AMOUNTS: &[(&str, &[u64])] = &[
    ("usd", &[100, 500, 1000, 10000]),
    ("jpy", &[1000, 5000, 10000, 50000, 100000]),
    ("eur", &[100, 1000]),
    ("cny", &[10, 100, 1000]),
    ("vnd", &[100000, 500000, 1000000]),
    ("thb", &[100, 500, 1000]),
    ("twd", &[1000]),
    ("php", &[1000]),
];

pub fn currency(slug: &str) -> Option<&'static Currency> {
    CURRENCIES.iter().find(|c| c.slug == slug)
}

impl Currency {
    pub fn metric(&self) -> String {
        format!("fx_{}", self.slug)
    }
    pub fn weekly(&self) -> bool {
        self.quote == Quote::Weekly
    }
    /// "100엔", "1달러"
    pub fn unit_label(&self) -> String {
        format!("{}{}", if self.unit == 1 { "1".to_string() } else { self.unit.to_string() }, self.code)
    }
    pub fn view(&self) -> CurrencyView {
        let (source, rate_name) = match self.quote {
            Quote::Daily(_) => ("한국수출입은행", "매매기준율"),
            Quote::PerEuro => ("이탈리아은행", "참고 환율"),
            Quote::Weekly => ("관세청", "주간 고시환율"),
        };
        CurrencyView {
            code: self.code,
            slug: self.slug,
            name: self.name,
            label: self.label,
            country: self.country,
            unit: self.unit,
            unit_label: self.unit_label(),
            name_topic: josa(self.name, "은", "는"),
            decimals: self.decimals,
            weekly: self.weekly(),
            derived: self.quote == Quote::PerEuro,
            rate_name,
            source,
            url: crate::routes::reverse("exchange_rate_currency", &[self.slug.to_string()]).expect("route"),
        }
    }
}

#[derive(Serialize, Clone)]
pub struct CurrencyView {
    pub code: &'static str,
    pub slug: &'static str,
    pub name: &'static str,
    pub label: &'static str,
    pub country: &'static str,
    pub unit: u32,
    pub unit_label: String,
    /// "일본 엔은", "미국 달러는"
    pub name_topic: String,
    pub decimals: usize,
    /// One rate a week instead of one a business day.
    pub weekly: bool,
    /// Calculated by this site from two rates of the source, which the pages
    /// must say (terms of Banca d'Italia).
    pub derived: bool,
    pub rate_name: &'static str,
    pub source: &'static str,
    pub url: String,
}

/// 1234567.891 -> "1,234,567.89" (decimals places, half away from zero).
pub fn fmt_num(value: f64, decimals: usize) -> String {
    let text = format!("{:.*}", decimals, value.abs());
    let (int, frac) = match text.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (text.clone(), None),
    };
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let negative = value < 0.0 && text.chars().any(|c| c.is_ascii_digit() && c != '0');
    let mut out = if negative { format!("-{grouped}") } else { grouped };
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    out
}

/// "+1.23" / "-0.50" / "0.00"
pub fn signed(value: f64, decimals: usize) -> String {
    let s = fmt_num(value, decimals);
    if value > 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0') { format!("+{s}") } else { s }
}

#[derive(Serialize, Clone, Debug)]
pub struct Change {
    pub diff: String,
    pub pct: String,
    /// "up", "down" or "flat" (CSS class).
    pub dir: &'static str,
}

fn change(from: f64, to: f64) -> Change {
    change_with(from, to, 2)
}

/// Difference and percent change from `from` to `to` (2 decimals).
pub fn change_of(from: f64, to: f64) -> Change {
    change(from, to)
}

/// Like `change`, with `decimals` places for the difference.
fn change_with(from: f64, to: f64, decimals: usize) -> Change {
    let diff = to - from;
    let pct = if from != 0.0 { diff / from * 100.0 } else { 0.0 };
    let dir = if (diff * 100.0).round() > 0.0 {
        "up"
    } else if (diff * 100.0).round() < 0.0 {
        "down"
    } else {
        "flat"
    };
    Change { diff: signed(diff, decimals), pct: format!("{}%", signed(pct, 2)), dir }
}

#[derive(Serialize, Clone, Debug)]
pub struct Chart {
    pub key: &'static str,
    pub label: &'static str,
    /// SVG polyline points in a 600x200 box.
    pub points: String,
    pub high: String,
    pub low: String,
    pub start: String,
    pub end: String,
    pub change: Change,
}

const CHART_W: f64 = 600.0;
const CHART_H: f64 = 200.0;

/// Polyline points scaled into a width x height box (y grows downward).
pub fn polyline(values: &[f64], width: f64, height: f64) -> String {
    if values.is_empty() {
        return String::new();
    }
    let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let span = if hi > lo { hi - lo } else { 1.0 };
    let step = if values.len() > 1 { width / (values.len() - 1) as f64 } else { 0.0 };
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let y = if hi > lo { height - (v - lo) / span * height } else { height / 2.0 };
            format!("{:.1},{:.1}", i as f64 * step, y)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn chart(key: &'static str, label: &'static str, series: &[(NaiveDate, f64)], decimals: usize) -> Option<Chart> {
    if series.len() < 2 {
        return None;
    }
    let values: Vec<f64> = series.iter().map(|p| p.1).collect();
    let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    Some(Chart {
        key,
        label,
        points: polyline(&values, CHART_W, CHART_H),
        high: fmt_num(hi, decimals),
        low: fmt_num(lo, decimals),
        start: series[0].0.to_string(),
        end: series[series.len() - 1].0.to_string(),
        change: change_with(values[0], values[values.len() - 1], decimals),
    })
}

#[derive(Serialize, Clone, Debug)]
pub struct PeriodChange {
    pub label: &'static str,
    pub since: String,
    pub change: Change,
}

#[derive(Serialize, Clone, Debug)]
pub struct Row {
    pub date: String,
    pub rate: String,
    pub change: Option<Change>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Extreme {
    pub rate: String,
    pub date: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Summary {
    /// Latest rate as a number (for the converter script).
    pub value: f64,
    pub rate: String,
    pub date: String,
    pub change: Option<Change>,
    pub periods: Vec<PeriodChange>,
    pub high: Extreme,
    pub low: Extreme,
    pub average: String,
    pub charts: Vec<Chart>,
    pub recent: Vec<Row>,
    pub sparkline: String,
}

/// Value on `date` or the last trading day before it.
fn value_on_or_before(series: &[(NaiveDate, f64)], date: NaiveDate) -> Option<(NaiveDate, f64)> {
    series.iter().rev().find(|p| p.0 <= date).copied()
}

/// Figures for one currency from its observations sorted by date (oldest first).
pub fn summarize(series: &[(NaiveDate, f64)]) -> Option<Summary> {
    summarize_with(series, 2)
}

/// [`summarize`] with `decimals` places for prices and differences.
pub fn summarize_with(series: &[(NaiveDate, f64)], decimals: usize) -> Option<Summary> {
    let change = |from: f64, to: f64| change_with(from, to, decimals);
    let (last_date, last) = *series.last()?;
    let previous = series.len().checked_sub(2).map(|i| series[i].1);
    let mut periods = Vec::new();
    for (label, days) in [("1주", 7), ("1개월", 30), ("3개월", 91), ("1년", 365)] {
        let since = last_date - Duration::days(days);
        if series[0].0 > since {
            continue;
        }
        if let Some((d, v)) = value_on_or_before(series, since) {
            periods.push(PeriodChange { label, since: d.to_string(), change: change(v, last) });
        }
    }
    let year: Vec<(NaiveDate, f64)> = series.iter().filter(|p| p.0 > last_date - Duration::days(365)).copied().collect();
    let high = year.iter().fold(year[0], |m, p| if p.1 >= m.1 { *p } else { m });
    let low = year.iter().fold(year[0], |m, p| if p.1 <= m.1 { *p } else { m });
    let average = year.iter().map(|p| p.1).sum::<f64>() / year.len() as f64;
    let window =
        |days: i64| -> Vec<(NaiveDate, f64)> { series.iter().filter(|p| p.0 > last_date - Duration::days(days)).copied().collect() };
    let charts: Vec<Chart> = [("1m", "1개월", 31), ("3m", "3개월", 92), ("1y", "1년", 366)]
        .into_iter()
        .filter_map(|(k, l, d)| chart(k, l, &window(d), decimals))
        .collect();
    let month: Vec<f64> = window(31).iter().map(|p| p.1).collect();
    let recent: Vec<Row> = series
        .iter()
        .enumerate()
        .rev()
        .take(20)
        .map(|(i, (d, v))| Row {
            date: d.to_string(),
            rate: fmt_num(*v, decimals),
            change: if i > 0 { Some(change(series[i - 1].1, *v)) } else { None },
        })
        .collect();
    Some(Summary {
        value: last,
        rate: fmt_num(last, decimals),
        date: last_date.to_string(),
        change: previous.map(|p| change(p, last)),
        periods,
        high: Extreme { rate: fmt_num(high.1, decimals), date: high.0.to_string() },
        low: Extreme { rate: fmt_num(low.1, decimals), date: low.0.to_string() },
        average: fmt_num(average, decimals),
        charts,
        recent,
        sparkline: polyline(&month, 100.0, 24.0),
    })
}

/// Word plus the right particle: josa("엔", "은", "는") -> "엔은", josa("달러", ...) -> "달러는".
/// Digits are read in Korean (0 영, 1 일, 3 삼, 6 육, 7 칠, 8 팔 end in a consonant).
pub fn josa(word: &str, with_final: &str, without_final: &str) -> String {
    let has_final = match word.chars().last() {
        Some(ch @ '가'..='힣') => (ch as u32 - '가' as u32) % 28 != 0,
        Some(ch) => "013678".contains(ch),
        None => false,
    };
    format!("{word}{}", if has_final { with_final } else { without_final })
}

/// Typical bank cash spread over the base rate for USD (KB, Hana: 1.75%).
/// Shown as an editable example; other currencies are often higher.
pub const CASH_SPREAD_PCT: f64 = 1.75;

/// "1만", "5,000" -> as people type amounts: 10000 -> "1만", 1500 -> "1500".
pub fn korean_amount(amount: u64) -> String {
    if amount >= 10000 && amount % 10000 == 0 { format!("{}만", amount / 10000) } else { amount.to_string() }
}

impl Currency {
    pub fn has_amount(&self, amount: u64) -> bool {
        self.amounts.contains(&amount)
    }
    /// Whether this amount page is meant for search (indexed + in the sitemap).
    pub fn indexes_amount(&self, amount: u64) -> bool {
        self.has_amount(amount) && INDEXED_AMOUNTS.iter().any(|(slug, amounts)| *slug == self.slug && amounts.contains(&amount))
    }
    /// "/projects/exchange-rate/jpy/10000/"
    pub fn amount_url(&self, amount: u64) -> String {
        crate::routes::reverse("exchange_rate_amount", &[self.slug.to_string(), amount.to_string()]).expect("route")
    }
    /// "1만엔", "100달러"
    pub fn amount_name(&self, amount: u64) -> String {
        format!("{}{}", korean_amount(amount), self.unit_name)
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct AmountRow {
    pub from: String,
    pub to: String,
    /// Page for this foreign amount, if it has one.
    pub url: Option<String>,
}

fn won_decimals(won: f64) -> usize {
    if won < 100.0 { 2 } else { 0 }
}

/// Quick conversion table: foreign amounts in won, and won amounts in the currency.
pub fn amount_tables(cur: &Currency, rate: f64) -> (Vec<AmountRow>, Vec<AmountRow>) {
    let per_unit = rate / cur.unit as f64;
    let to_won = cur
        .amounts
        .iter()
        .map(|a| {
            let won = *a as f64 * per_unit;
            AmountRow {
                from: format!("{} {}", fmt_num(*a as f64, 0), cur.code),
                to: format!("{}원", fmt_num(won, won_decimals(won))),
                url: Some(cur.amount_url(*a)),
            }
        })
        .collect();
    let from_won = [10000.0, 50000.0, 100000.0, 500000.0, 1000000.0, 10000000.0]
        .iter()
        .map(|w| AmountRow {
            from: format!("{}원", fmt_num(*w, 0)),
            to: format!("{} {}", fmt_num(w / per_unit, cur.decimals), cur.code),
            url: None,
        })
        .collect();
    (to_won, from_won)
}

#[derive(Serialize, Clone, Debug)]
pub struct WonPoint {
    pub won: String,
    pub date: String,
}

/// One foreign amount in won: today, at the bank, and over the past year.
#[derive(Serialize, Clone, Debug)]
pub struct AmountView {
    pub amount: u64,
    /// "1만엔은", "1만엔을"
    pub name_topic: String,
    pub name_object: String,
    /// "10,000"
    pub amount_text: String,
    /// "1만엔"
    pub name: String,
    pub won_value: f64,
    pub won: String,
    pub date: String,
    /// Estimated won to buy this amount in cash at CASH_SPREAD_PCT, and with 90% preference.
    pub cash_buy: String,
    pub cash_buy_pref90: String,
    pub cash_sell: String,
    pub month_ago: Option<WonPoint>,
    pub month_change: Option<Change>,
    pub year_high: WonPoint,
    pub year_low: WonPoint,
}

pub fn amount_view(cur: &Currency, amount: u64, series: &[(NaiveDate, f64)]) -> Option<AmountView> {
    let (last_date, last) = *series.last()?;
    let factor = amount as f64 / cur.unit as f64;
    let won_text = |rate: f64| {
        let won = rate * factor;
        fmt_num(won, won_decimals(won))
    };
    let won = last * factor;
    let spread = CASH_SPREAD_PCT / 100.0;
    let month = value_on_or_before(series, last_date - Duration::days(30)).filter(|_| series[0].0 <= last_date - Duration::days(30));
    let year: Vec<(NaiveDate, f64)> = series.iter().filter(|p| p.0 > last_date - Duration::days(365)).copied().collect();
    let high = year.iter().fold(year[0], |m, p| if p.1 >= m.1 { *p } else { m });
    let low = year.iter().fold(year[0], |m, p| if p.1 <= m.1 { *p } else { m });
    Some(AmountView {
        amount,
        name_topic: josa(&cur.amount_name(amount), "은", "는"),
        name_object: josa(&cur.amount_name(amount), "을", "를"),
        amount_text: fmt_num(amount as f64, 0),
        name: cur.amount_name(amount),
        won_value: won,
        won: won_text(last),
        date: last_date.to_string(),
        cash_buy: won_text(last * (1.0 + spread)),
        cash_buy_pref90: won_text(last * (1.0 + spread * 0.1)),
        cash_sell: won_text(last * (1.0 - spread)),
        month_ago: month.map(|(d, v)| WonPoint { won: won_text(v), date: d.to_string() }),
        month_change: month.map(|(_, v)| change_with(v * factor, won, won_decimals(won))),
        year_high: WonPoint { won: won_text(high.1), date: high.0.to_string() },
        year_low: WonPoint { won: won_text(low.1), date: low.0.to_string() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(fmt_num(1234567.891, 2), "1,234,567.89");
        assert_eq!(fmt_num(999.0, 0), "999");
        assert_eq!(fmt_num(-1500.5, 1), "-1,500.5");
        assert_eq!(fmt_num(-0.001, 2), "0.00");
        assert_eq!(signed(1.5, 2), "+1.50");
    }

    #[test]
    fn currencies_are_unique_and_routable() {
        for (i, a) in CURRENCIES.iter().enumerate() {
            assert_eq!(a.slug, a.code.to_lowercase());
            assert!(
                CURRENCIES[i + 1..].iter().all(|b| b.slug != a.slug && (!matches!(b.quote, Daily(_)) || b.quote != a.quote)),
                "{}",
                a.code
            );
            assert!(a.metric().len() <= 32);
            assert_eq!(a.view().url, format!("/projects/exchange-rate/{}/", a.slug));
        }
    }

    #[test]
    fn names_the_source_of_each_rate() {
        let of = |quote: Quote| -> Vec<&str> { CURRENCIES.iter().filter(|c| c.quote == quote).map(|c| c.code).collect() };
        assert_eq!(of(PerEuro), ["VND", "TWD", "PHP", "INR", "MNT"]);
        assert_eq!(of(Weekly), ["RUB"]);
        assert_eq!(currency("jpy").unwrap().quote, Daily("JPY(100)"));
        let named = |slug: &str| {
            let v = currency(slug).unwrap().view();
            (v.source, v.rate_name, v.weekly, v.derived)
        };
        assert_eq!(named("usd"), ("한국수출입은행", "매매기준율", false, false));
        assert_eq!(named("vnd"), ("이탈리아은행", "참고 환율", false, true));
        assert_eq!(named("rub"), ("관세청", "주간 고시환율", true, false));
    }

    #[test]
    fn summarizes_series() {
        let mut series = Vec::new();
        let start = d("2025-01-01");
        for i in 0..400 {
            series.push((start + Duration::days(i), 1300.0 + i as f64));
        }
        let s = summarize(&series).unwrap();
        assert_eq!(s.rate, "1,699.00");
        assert_eq!(s.change.as_ref().unwrap().diff, "+1.00");
        assert_eq!(s.change.as_ref().unwrap().dir, "up");
        assert_eq!(s.periods.iter().map(|p| p.label).collect::<Vec<_>>(), ["1주", "1개월", "3개월", "1년"]);
        assert_eq!(s.periods[0].change.diff, "+7.00");
        assert_eq!(s.high.rate, "1,699.00");
        assert_eq!(s.low.date, (series[399].0 - Duration::days(364)).to_string());
        assert_eq!(s.charts.len(), 3);
        assert_eq!(s.recent.len(), 20);
        assert_eq!(s.recent[0].date, series[399].0.to_string());

        let whole = summarize_with(&series, 0).unwrap();
        assert_eq!((whole.rate.as_str(), whole.change.unwrap().diff.as_str()), ("1,699", "+1"));
        assert_eq!((whole.charts[0].high.as_str(), whole.average.contains('.')), ("1,699", false));

        let short = summarize(&series[..1]).unwrap();
        assert!(short.change.is_none() && short.periods.is_empty() && short.charts.is_empty());
        assert!(summarize(&[]).is_none());
    }

    #[test]
    fn polyline_scales_into_box() {
        assert_eq!(polyline(&[1.0, 3.0, 2.0], 100.0, 10.0), "0.0,10.0 50.0,0.0 100.0,5.0");
        assert_eq!(polyline(&[5.0, 5.0], 10.0, 10.0), "0.0,5.0 10.0,5.0");
    }

    #[test]
    fn picks_particles() {
        assert_eq!(josa("1만엔", "은", "는"), "1만엔은");
        assert_eq!(josa("100달러", "을", "를"), "100달러를");
        assert_eq!(josa("일본 엔", "은", "는"), "일본 엔은");
        assert_eq!(josa("USD 1", "은", "는"), "USD 1은");
    }

    #[test]
    fn names_amounts() {
        let jpy = currency("jpy").unwrap();
        assert_eq!(jpy.amount_name(10000), "1만엔");
        assert_eq!(jpy.amount_name(1000), "1000엔");
        assert_eq!(currency("vnd").unwrap().amount_name(1000000), "100만동");
        assert!(jpy.has_amount(10000) && !jpy.has_amount(12345));
    }

    #[test]
    fn indexes_only_searched_amounts() {
        for (slug, amounts) in INDEXED_AMOUNTS {
            let cur = currency(slug).expect("indexed currency exists");
            for a in *amounts {
                assert!(cur.has_amount(*a), "{slug}/{a} is indexed but has no page");
            }
        }
        assert!(currency("usd").unwrap().indexes_amount(500));
        assert!(!currency("usd").unwrap().indexes_amount(1));
        assert!(!currency("sek").unwrap().indexes_amount(100));
        let indexed: usize = CURRENCIES.iter().map(|c| c.amounts.iter().filter(|a| c.indexes_amount(**a)).count()).sum();
        assert_eq!(indexed, 22);
    }

    #[test]
    fn values_an_amount() {
        let jpy = currency("jpy").unwrap();
        let start = d("2025-11-01");
        let series: Vec<(NaiveDate, f64)> = (0..400).map(|i| (start + Duration::days(i), 800.0 + i as f64 / 10.0)).collect();
        let v = amount_view(jpy, 10000, &series).unwrap();
        assert_eq!(v.name, "1만엔");
        assert_eq!(v.won, "83,990"); // 839.9 per 100 yen x 100
        assert_eq!(v.cash_buy, "85,460"); // +1.75%
        assert_eq!(v.cash_buy_pref90, "84,137");
        assert_eq!(v.month_ago.as_ref().unwrap().won, "83,690");
        assert_eq!(v.month_change.as_ref().unwrap().diff, "+300");
        assert_eq!(v.year_low.won, "80,350"); // first day inside the 52-week window
        assert!(amount_view(jpy, 10000, &[]).is_none());
    }

    #[test]
    fn converts_amounts_per_unit() {
        let jpy = currency("jpy").unwrap();
        let (to_won, from_won) = amount_tables(jpy, 900.0);
        assert_eq!(to_won[1].from, "1,000 JPY");
        assert_eq!(to_won[1].to, "9,000원");
        assert_eq!(to_won[1].url.as_deref(), Some("/projects/exchange-rate/jpy/1000/"));
        assert_eq!(from_won[0].to, "1,111 JPY");
    }
}
