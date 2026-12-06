//! Monthly take-home pay from an annual salary (server-side port of
//! `static/projects/js/salary-calculator.js`), for the per-amount pages
//! ("연봉 4000 실수령액") and the salary table.
//!
//! The withholding table is read from the JS file itself so the two never
//! drift; the yearly rates below must be updated together with `RATES` there.

use std::sync::LazyLock;

use serde::Serialize;

use crate::fx::fmt_num;

const JS: &str = include_str!("../static/projects/js/salary-calculator.js");

/// 근로소득 간이세액표: [월급여 하한(천원), 가족 1~11명 세액 ÷ 10].
static TABLE: LazyLock<Vec<[f64; 12]>> = LazyLock::new(|| {
    let start = JS.find("const TABLE = ").expect("TABLE in salary-calculator.js") + "const TABLE = ".len();
    let end = start + JS[start..].find(";\n").expect("end of TABLE");
    serde_json::from_str(&JS[start..end]).expect("TABLE is a JSON array")
});

pub struct Rates {
    pub year: i32,
    pub pension: f64,
    pub health: f64,
    pub care: f64,
    pub employment: f64,
}

/// Years the calculator supports (same as RATES in the JS).
pub const RATES: &[Rates] = &[
    Rates { year: 2026, pension: 0.0475, health: 0.03595, care: 0.9448 / 7.19, employment: 0.009 },
    Rates { year: 2027, pension: 0.05, health: 0.03595, care: 0.9994 / 7.19, employment: 0.009 },
];
const PENSION_MIN: f64 = 410000.0;
const PENSION_MAX: f64 = 6590000.0;

/// Default assumption on the pages: 식대 20만 원 비과세.
pub const DEFAULT_NON_TAXABLE: f64 = 200000.0;

pub fn rates(year: i32) -> Option<&'static Rates> {
    RATES.iter().find(|r| r.year == year)
}

/// The year to show by default: this year if supported, else the closest.
pub fn current_year() -> i32 {
    use chrono::Datelike;
    let y = crate::util::today_kst().year();
    y.clamp(RATES[0].year, RATES[RATES.len() - 1].year)
}

fn floor10(v: f64) -> f64 {
    (v / 10.0).floor() * 10.0
}

fn table_tax(monthly: f64, family: usize) -> f64 {
    let table = &*TABLE;
    let thousand = monthly / 1000.0;
    let column = family.min(11);
    if thousand < table[0][0] {
        return 0.0;
    }
    if thousand > 10000.0 {
        let base = table[table.len() - 1][column] * 10.0;
        let over = monthly - 10_000_000.0;
        return if monthly <= 14_000_000.0 {
            base + over * 0.98 * 0.35 + 25000.0
        } else if monthly <= 28_000_000.0 {
            base + 1_397_000.0 + (monthly - 14_000_000.0) * 0.98 * 0.38
        } else if monthly <= 30_000_000.0 {
            base + 6_610_600.0 + (monthly - 28_000_000.0) * 0.98 * 0.4
        } else if monthly <= 45_000_000.0 {
            base + 7_394_600.0 + (monthly - 30_000_000.0) * 0.4
        } else if monthly <= 87_000_000.0 {
            base + 13_394_600.0 + (monthly - 45_000_000.0) * 0.42
        } else {
            base + 31_034_600.0 + (monthly - 87_000_000.0) * 0.45
        };
    }
    let row = table.partition_point(|r| r[0] <= thousand) - 1;
    let mut tax = table[row][column] * 10.0;
    if family > 11 {
        tax -= (table[row][10] - table[row][11]) * 10.0 * (family - 11) as f64;
    }
    tax.max(0.0)
}

fn child_credit(children: usize) -> f64 {
    match children {
        0 => 0.0,
        1 => 20830.0,
        n => 45830.0 + (n - 2) as f64 * 33330.0,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub annual: f64,
    pub non_taxable: f64,
    pub family: usize,
    pub children: usize,
    pub includes_severance: bool,
}

impl Input {
    pub fn simple(annual: f64) -> Self {
        Input { annual, non_taxable: DEFAULT_NON_TAXABLE, family: 1, children: 0, includes_severance: false }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pay {
    pub gross: f64,
    pub pension: f64,
    pub health: f64,
    pub care: f64,
    pub employment: f64,
    pub income_tax: f64,
    pub local_tax: f64,
    pub deductions: f64,
    pub net: f64,
}

pub fn calculate(rate: &Rates, input: Input) -> Pay {
    let gross = input.annual / if input.includes_severance { 13.0 } else { 12.0 };
    let taxable = (gross - input.non_taxable).max(0.0);
    let pension_base = ((taxable / 1000.0).floor() * 1000.0).clamp(PENSION_MIN, PENSION_MAX);
    let pension = floor10(pension_base * rate.pension);
    let health = floor10(taxable * rate.health);
    let care = floor10(health * rate.care);
    let employment = floor10(taxable * rate.employment);
    let income_tax = floor10((table_tax(taxable, input.family) - child_credit(input.children)).max(0.0));
    let local_tax = floor10(income_tax * 0.1);
    let deductions = pension + health + care + employment + income_tax + local_tax;
    Pay { gross, pension, health, care, employment, income_tax, local_tax, deductions, net: gross - deductions }
}

/// Amounts with their own page, in 만원: 1,800만~1억 every 100만, then every 1,000만 to 2억, then 2.5억·3억.
pub fn page_amounts() -> Vec<u32> {
    let mut v: Vec<u32> = (18..=100).map(|x| x * 100).collect();
    v.extend((11..=20).map(|x| x * 1000));
    v.extend([25000, 30000]);
    v
}

pub fn has_page(manwon: u32) -> bool {
    page_amounts().contains(&manwon)
}

/// 4000 -> "4,000만", 10000 -> "1억", 15000 -> "1억 5,000만"
pub fn manwon_label(manwon: u32) -> String {
    let (eok, rest) = (manwon / 10000, manwon % 10000);
    match (eok, rest) {
        (0, r) => format!("{}만", fmt_num(r as f64, 0)),
        (e, 0) => format!("{e}억"),
        (e, r) => format!("{e}억 {}만", fmt_num(r as f64, 0)),
    }
}

pub fn page_url(manwon: u32) -> String {
    crate::routes::reverse("salary_amount", &[manwon.to_string()]).expect("route")
}

fn won(v: f64) -> String {
    fmt_num(v.round(), 0)
}

#[derive(Serialize, Clone, Debug)]
pub struct PayView {
    pub gross: String,
    pub pension: String,
    pub health: String,
    pub care: String,
    pub employment: String,
    pub income_tax: String,
    pub local_tax: String,
    pub deductions: String,
    pub net: String,
    pub net_annual: String,
    /// Deductions as a share of the monthly gross, "11.9".
    pub rate: String,
    pub net_raw: f64,
}

impl From<Pay> for PayView {
    fn from(p: Pay) -> Self {
        PayView {
            gross: won(p.gross),
            pension: won(p.pension),
            health: won(p.health),
            care: won(p.care),
            employment: won(p.employment),
            income_tax: won(p.income_tax),
            local_tax: won(p.local_tax),
            deductions: won(p.deductions),
            net: won(p.net),
            net_annual: won(p.net * 12.0),
            rate: if p.gross > 0.0 { fmt_num(p.deductions / p.gross * 100.0, 1) } else { "0".into() },
            net_raw: p.net,
        }
    }
}

/// Short Korean money text for headlines: 2935803 -> "약 293만 원".
pub fn approx_manwon(v: f64) -> String {
    format!("약 {}만 원", fmt_num((v / 10000.0).round(), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_withholding_table() {
        assert!(TABLE.len() > 500);
        assert_eq!(TABLE[0][0], 1060.0);
    }

    #[test]
    fn matches_examples_on_calculator_page() {
        // Values printed in templates/salary-calculator.html (2026, 1인, 식대 20만).
        let r = rates(2026).unwrap();
        let p = calculate(r, Input::simple(30_000_000.0));
        assert_eq!(p.deductions, 255_560.0);
        let p = calculate(r, Input::simple(40_000_000.0));
        assert_eq!(p.deductions, 397_530.0);
        assert_eq!(won(p.net), "2,935,803");
        let p = calculate(r, Input::simple(50_000_000.0));
        assert_eq!(p.deductions, 595_080.0);
        let p = calculate(r, Input::simple(100_000_000.0));
        assert_eq!(p.deductions, 1_802_410.0);
    }

    #[test]
    fn more_family_means_less_tax() {
        let r = rates(2026).unwrap();
        let one = calculate(r, Input::simple(60_000_000.0));
        let four = calculate(r, Input { family: 4, children: 2, ..Input::simple(60_000_000.0) });
        assert!(four.income_tax < one.income_tax);
        assert!(calculate(r, Input::simple(10_000_000.0)).income_tax == 0.0);
    }

    #[test]
    fn labels_and_pages() {
        assert_eq!(manwon_label(4000), "4,000만");
        assert_eq!(manwon_label(10000), "1억");
        assert_eq!(manwon_label(15000), "1억 5,000만");
        assert!(has_page(4500) && has_page(20000) && has_page(30000));
        assert!(!has_page(4550) && !has_page(100));
        assert_eq!(page_url(4000), "/projects/salary-calculator/4000/");
        assert_eq!(approx_manwon(2_935_803.0), "약 294만 원");
    }
}
