//! Exchange rates: the currencies the site covers (Bank of Korea ECOS table
//! 731Y001, daily KRW rates) and the figures the rate pages show, computed
//! from stored observations (`projects_macroobservation`, metric `fx_<slug>`).

use chrono::{Duration, NaiveDate};
use serde::Serialize;

pub const ECOS_STAT: &str = "731Y001";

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
    /// ECOS quotes some currencies per 100 units (JPY, VND, IDR).
    pub unit: u32,
    /// ECOS item code in table 731Y001.
    pub ecos_item: &'static str,
    /// Decimal places when showing an amount in this currency.
    pub decimals: usize,
    /// Amounts for the quick conversion table.
    pub amounts: &'static [f64],
}

const fn c(
    code: &'static str,
    slug: &'static str,
    name: &'static str,
    label: &'static str,
    country: &'static str,
    unit: u32,
    ecos_item: &'static str,
    decimals: usize,
    amounts: &'static [f64],
) -> Currency {
    Currency { code, slug, name, label, country, unit, ecos_item, decimals, amounts }
}

const SMALL: &[f64] = &[1.0, 10.0, 50.0, 100.0, 500.0, 1000.0, 10000.0];
const MID: &[f64] = &[100.0, 500.0, 1000.0, 5000.0, 10000.0, 50000.0];
const LARGE: &[f64] = &[10000.0, 50000.0, 100000.0, 500000.0, 1000000.0, 10000000.0];

/// Order = order on the hub page (search demand first).
pub static CURRENCIES: &[Currency] = &[
    c("USD", "usd", "미국 달러", "달러", "미국", 1, "0000001", 2, SMALL),
    c("JPY", "jpy", "일본 엔", "엔화", "일본", 100, "0000002", 0, &[100.0, 1000.0, 5000.0, 10000.0, 50000.0, 100000.0, 1000000.0]),
    c("EUR", "eur", "유로", "유로", "유럽", 1, "0000003", 2, SMALL),
    c("CNY", "cny", "중국 위안", "위안화", "중국", 1, "0000053", 2, SMALL),
    c("VND", "vnd", "베트남 동", "베트남 동", "베트남", 100, "0000035", 0, LARGE),
    c("THB", "thb", "태국 바트", "바트", "태국", 1, "0000028", 2, MID),
    c("TWD", "twd", "대만 달러", "대만 달러", "대만", 1, "0000031", 0, MID),
    c("PHP", "php", "필리핀 페소", "페소", "필리핀", 1, "0000034", 2, MID),
    c("AUD", "aud", "호주 달러", "호주 달러", "호주", 1, "0000017", 2, SMALL),
    c("GBP", "gbp", "영국 파운드", "파운드", "영국", 1, "0000012", 2, SMALL),
    c("HKD", "hkd", "홍콩 달러", "홍콩 달러", "홍콩", 1, "0000015", 2, SMALL),
    c("SGD", "sgd", "싱가포르 달러", "싱가포르 달러", "싱가포르", 1, "0000024", 2, SMALL),
    c("CAD", "cad", "캐나다 달러", "캐나다 달러", "캐나다", 1, "0000013", 2, SMALL),
    c("NZD", "nzd", "뉴질랜드 달러", "뉴질랜드 달러", "뉴질랜드", 1, "0000026", 2, SMALL),
    c("CHF", "chf", "스위스 프랑", "스위스 프랑", "스위스", 1, "0000014", 2, SMALL),
    c("IDR", "idr", "인도네시아 루피아", "루피아", "인도네시아", 100, "0000029", 0, LARGE),
    c("MYR", "myr", "말레이시아 링깃", "링깃", "말레이시아", 1, "0000025", 2, SMALL),
    c("INR", "inr", "인도 루피", "루피", "인도", 1, "0000037", 0, MID),
    c("MNT", "mnt", "몽골 투그릭", "투그릭", "몽골", 1, "0000032", 0, LARGE),
    c("AED", "aed", "아랍에미리트 디르함", "디르함", "두바이", 1, "0000023", 2, SMALL),
    c("SEK", "sek", "스웨덴 크로나", "크로나", "스웨덴", 1, "0000016", 2, SMALL),
    c("RUB", "rub", "러시아 루블", "루블", "러시아", 1, "0000043", 0, MID),
];

pub fn currency(slug: &str) -> Option<&'static Currency> {
    CURRENCIES.iter().find(|c| c.slug == slug)
}

impl Currency {
    pub fn metric(&self) -> String {
        format!("fx_{}", self.slug)
    }
    /// "100엔", "1달러"
    pub fn unit_label(&self) -> String {
        format!("{}{}", if self.unit == 1 { "1".to_string() } else { self.unit.to_string() }, self.code)
    }
    pub fn view(&self) -> CurrencyView {
        CurrencyView {
            code: self.code,
            slug: self.slug,
            name: self.name,
            label: self.label,
            country: self.country,
            unit: self.unit,
            unit_label: self.unit_label(),
            decimals: self.decimals,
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
    pub decimals: usize,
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
fn signed(value: f64, decimals: usize) -> String {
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
    let diff = to - from;
    let pct = if from != 0.0 { diff / from * 100.0 } else { 0.0 };
    let dir = if (diff * 100.0).round() > 0.0 {
        "up"
    } else if (diff * 100.0).round() < 0.0 {
        "down"
    } else {
        "flat"
    };
    Change { diff: signed(diff, 2), pct: format!("{}%", signed(pct, 2)), dir }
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

fn chart(key: &'static str, label: &'static str, series: &[(NaiveDate, f64)]) -> Option<Chart> {
    if series.len() < 2 {
        return None;
    }
    let values: Vec<f64> = series.iter().map(|p| p.1).collect();
    let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    Some(Chart {
        key,
        label,
        points: polyline(&values, CHART_W, CHART_H),
        high: fmt_num(hi, 2),
        low: fmt_num(lo, 2),
        start: series[0].0.to_string(),
        end: series[series.len() - 1].0.to_string(),
        change: change(values[0], values[values.len() - 1]),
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
        .filter_map(|(k, l, d)| chart(k, l, &window(d)))
        .collect();
    let month: Vec<f64> = window(31).iter().map(|p| p.1).collect();
    let recent: Vec<Row> = series
        .iter()
        .enumerate()
        .rev()
        .take(20)
        .map(|(i, (d, v))| Row {
            date: d.to_string(),
            rate: fmt_num(*v, 2),
            change: if i > 0 { Some(change(series[i - 1].1, *v)) } else { None },
        })
        .collect();
    Some(Summary {
        value: last,
        rate: fmt_num(last, 2),
        date: last_date.to_string(),
        change: previous.map(|p| change(p, last)),
        periods,
        high: Extreme { rate: fmt_num(high.1, 2), date: high.0.to_string() },
        low: Extreme { rate: fmt_num(low.1, 2), date: low.0.to_string() },
        average: fmt_num(average, 2),
        charts,
        recent,
        sparkline: polyline(&month, 100.0, 24.0),
    })
}

#[derive(Serialize, Clone, Debug)]
pub struct AmountRow {
    pub from: String,
    pub to: String,
}

/// Quick conversion table: foreign amounts in won, and won amounts in the currency.
pub fn amount_tables(cur: &Currency, rate: f64) -> (Vec<AmountRow>, Vec<AmountRow>) {
    let per_unit = rate / cur.unit as f64;
    let to_won = cur
        .amounts
        .iter()
        .map(|a| AmountRow {
            from: format!("{} {}", fmt_num(*a, 0), cur.code),
            to: format!("{}원", fmt_num(a * per_unit, if a * per_unit < 100.0 { 2 } else { 0 })),
        })
        .collect();
    let from_won = [10000.0, 50000.0, 100000.0, 500000.0, 1000000.0, 10000000.0]
        .iter()
        .map(|w| AmountRow { from: format!("{}원", fmt_num(*w, 0)), to: format!("{} {}", fmt_num(w / per_unit, cur.decimals), cur.code) })
        .collect();
    (to_won, from_won)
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
            assert!(CURRENCIES[i + 1..].iter().all(|b| b.slug != a.slug && b.ecos_item != a.ecos_item), "{}", a.code);
            assert!(a.metric().len() <= 32);
            assert_eq!(a.view().url, format!("/projects/exchange-rate/{}/", a.slug));
        }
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
    fn converts_amounts_per_unit() {
        let jpy = currency("jpy").unwrap();
        let (to_won, from_won) = amount_tables(jpy, 900.0);
        assert_eq!(to_won[1].from, "1,000 JPY");
        assert_eq!(to_won[1].to, "9,000원");
        assert_eq!(from_won[0].to, "1,111 JPY");
    }
}
