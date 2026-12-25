//! Deposit, savings and loan rate comparison pages from products stored by
//! `jobs::finlife` (FSS "금융상품 한눈에"):
//! /projects/deposit-rates/, /projects/savings-rates/,
//! /projects/mortgage-rates/, /projects/jeonse-loan-rates/,
//! /projects/credit-loan-rates/.

use std::cmp::Ordering;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::fx::fmt_num;
use crate::handlers::realestate::won_text;
use crate::jobs::finlife::{BANK, SAVINGS_BANK};

/// Interest income tax (소득세 14% + 지방소득세 1.4%).
pub const TAX_RATE: f64 = 0.154;
pub const TERMS: &[u32] = &[6, 12, 24, 36];
/// Defaults of the calculators: 1,000만원 lump sum, 월 50만원.
pub const DEPOSIT_AMOUNT: f64 = 10_000_000.0;
pub const MONTHLY_AMOUNT: f64 = 500_000.0;
/// Rows of each ranking shown before "전체 보기" (`.pr-short` in finance-dashboard.css).
const SHORT_ROWS: usize = 10;

pub fn number(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', "").parse().ok(),
        _ => None,
    }
}

fn text(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn group_label(code: &str) -> &'static str {
    match code {
        BANK => "은행",
        SAVINGS_BANK => "저축은행",
        _ => "기타",
    }
}

/// Before-tax interest on a lump sum for `months` at `rate` % a year,
/// simple or monthly compound.
pub fn lump_interest(amount: f64, rate: f64, months: u32, compound: bool) -> f64 {
    let r = rate / 100.0;
    if compound { amount * ((1.0 + r / 12.0).powi(months as i32) - 1.0) } else { amount * r * months as f64 / 12.0 }
}

/// Before-tax interest on a monthly deposit paid at the start of each month.
pub fn installment_interest(monthly: f64, rate: f64, months: u32, compound: bool) -> f64 {
    let r = rate / 100.0;
    if compound {
        (1..=months).map(|k| monthly * ((1.0 + r / 12.0).powi(k as i32) - 1.0)).sum()
    } else {
        monthly * r / 12.0 * (months * (months + 1)) as f64 / 2.0
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TermRate {
    pub term: u32,
    pub base: Option<f64>,
    pub max: f64,
    pub compound: bool,
    pub kind: String,
}

impl TermRate {
    /// Ranking order: base rate, then preferential rate.
    fn by_base(&self, other: &Self) -> Ordering {
        self.base.unwrap_or(0.0).total_cmp(&other.base.unwrap_or(0.0)).then(self.max.total_cmp(&other.max))
    }
}

/// Options worth showing for each term, in term order: the highest base rate
/// first, then the option with the highest preferential rate when that is a
/// different one with a better maximum.
pub fn term_rates(options: &[Value]) -> Vec<TermRate> {
    let mut all: Vec<TermRate> = Vec::new();
    for o in options {
        let Ok(term) = text(o, "save_trm").parse::<u32>() else { continue };
        let base = number(o.get("intr_rate"));
        let Some(max) = number(o.get("intr_rate2")).or(base) else { continue };
        let mut kind = text(o, "intr_rate_type_nm");
        let rsrv = text(o, "rsrv_type_nm");
        if !rsrv.is_empty() {
            kind = format!("{rsrv} · {kind}");
        }
        all.push(TermRate { term, base, max, compound: text(o, "intr_rate_type") == "M", kind });
    }
    all.sort_by(|a, b| a.term.cmp(&b.term).then_with(|| b.by_base(a)));
    let mut out: Vec<TermRate> = Vec::new();
    for same_term in all.chunk_by(|a, b| a.term == b.term) {
        let first = &same_term[0];
        out.push(first.clone());
        // `>` keeps the earlier option on a tie, which has the higher base rate.
        let top = same_term.iter().fold(first, |best, r| if r.max > best.max { r } else { best });
        if top.max > first.max {
            out.push(top.clone());
        }
    }
    out
}

/// Limit in the short form of a table row: 300000 -> "30만원".
fn short_won(v: f64) -> String {
    if v % 10_000.0 == 0.0 { won_text((v / 10_000.0) as i64) } else { format!("{}원", fmt_num(v, 0)) }
}

/// Whether the product's notes state its limit per day ("일 1천원 이상
/// 10만원 이하", "매일 …"): `max_limit` itself carries no period.
fn daily_limit(notes: &str) -> bool {
    let words: Vec<&str> = notes.split_whitespace().collect();
    let amount = |w: &str| w.starts_with(|c: char| c.is_ascii_digit()) || w.starts_with("최대");
    words.iter().any(|w| w.contains("매일")) || words.windows(2).any(|w| w[0].trim_start_matches(['-', '·', '*']) == "일" && amount(w[1]))
}

/// The most a product takes of the compared amount: a month's payment of a
/// savings product, the lump sum of a deposit. None when it has no limit, or
/// a daily one, which says nothing about a month's payment.
fn payable_limit(limit: Option<f64>, notes: &str, installment: bool) -> Option<f64> {
    limit.filter(|_| !(installment && daily_limit(notes)))
}

/// 가입 대상 for the table row, cut short. None when anyone can join, so that
/// only products with a real condition carry the line. The disclosure's own
/// `join_deny` code is not reliable for this: products for pet owners or first
/// customers are often filed as "제한 없음".
fn join_note(member: &str) -> Option<String> {
    const CHARS: usize = 40;
    const ANYONE: &[&str] = &["개인", "실명의개인", "개인및개인사업자", "실명의개인및개인사업자"];
    const ANYONE_PREFIX: &[&str] = &["제한없음", "없음", "누구나", "모든고객"];
    let line = member.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_start_matches(|c: char| !c.is_alphanumeric());
    let key: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    if key.is_empty() || ANYONE.contains(&key.as_str()) || ANYONE_PREFIX.iter().any(|p| key.starts_with(p)) {
        return None;
    }
    let mut short: String = line.chars().take(CHARS).collect();
    if line.chars().count() > CHARS {
        short.push('…');
    }
    Some(short)
}

fn join_deny(code: &str) -> &'static str {
    match code {
        "1" => "제한 없음",
        "2" => "서민전용",
        "3" => "일부 제한",
        _ => "",
    }
}

type ProductRow = (String, String, String, String, String, String, String);

async fn load(db: &PgPool, kind: &str) -> anyhow::Result<(Vec<ProductRow>, Option<String>)> {
    let rows: Vec<ProductRow> = sqlx::query_as(
        "SELECT group_code, company_code, company, name, disclosed_month, base::text, options::text
         FROM projects_finproduct WHERE kind = $1 ORDER BY company, name",
    )
    .bind(kind)
    .fetch_all(db)
    .await?;
    let fetched: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_finproduct WHERE kind = $1 HAVING max(fetched_at) IS NOT NULL")
            .bind(kind)
            .fetch_optional(db)
            .await?;
    Ok((rows, fetched.map(|f| (f.0 + Duration::hours(9)).format("%Y-%m-%d %H:%M").to_string())))
}

fn month_text(m: &str) -> String {
    if m.len() == 6 { format!("{}년 {}월", &m[..4], m[4..].trim_start_matches('0')) } else { String::new() }
}

fn pct(v: f64) -> String {
    format!("{v:.2}%")
}

pub struct SavingsPage {
    pub kind: &'static str,
    pub route: &'static str,
    pub title: &'static str,
    pub installment: bool,
}

pub static DEPOSIT: SavingsPage = SavingsPage { kind: "deposit", route: "deposit_rates", title: "정기예금", installment: false };
pub static SAVING: SavingsPage = SavingsPage { kind: "saving", route: "savings_rates", title: "적금", installment: true };

/// /projects/deposit-rates/ and /projects/savings-rates/: one ranking for banks
/// and one for savings banks, both by the 12-month base rate. Preferential
/// rates depend on conditions few people meet, so they are only a sort option.
pub async fn savings(app: &Shared, req: Req, page: &SavingsPage) -> HandlerResult {
    let (rows, fetched_at) = load(&app.db, page.kind).await?;
    let amount = if page.installment { MONTHLY_AMOUNT } else { DEPOSIT_AMOUNT };
    let mut month = String::new();
    let mut products: Vec<(Option<TermRate>, Value)> = rows
        .into_iter()
        .filter_map(|(group, company_code, company, name, disclosed, base, options)| {
            let base: Value = serde_json::from_str(&base).ok()?;
            let options: Vec<Value> = serde_json::from_str(&options).ok()?;
            let rates = term_rates(&options);
            if rates.is_empty() {
                return None;
            }
            month = month.clone().max(disclosed);
            let twelve = rates.iter().find(|r| r.term == 12).cloned();
            let limit = number(base.get("max_limit")).filter(|v| *v > 0.0);
            let notes = format!("{} {}", text(&base, "spcl_cnd"), text(&base, "etc_note"));
            let payable = payable_limit(limit, &notes, page.installment);
            // Interest on more than the product takes cannot be earned.
            let paid = payable.map_or(amount, |l| l.min(amount));
            let interest = twelve.as_ref().and_then(|r| {
                let gross = if page.installment {
                    installment_interest(paid, r.base?, 12, r.compound)
                } else {
                    lump_interest(paid, r.base?, 12, r.compound)
                };
                Some(fmt_num((gross * (1.0 - TAX_RATE)).floor(), 0))
            });
            let twelve_view = twelve.as_ref().map(|r| json!({"max": pct(r.max), "base": r.base.map(pct), "kind": r.kind}));
            Some((
                twelve,
                json!({
                    "group_code": group,
                    "company_code": company_code,
                    "company": company,
                    "name": name,
                    "join_way": text(&base, "join_way"),
                    "join_member": text(&base, "join_member"),
                    "join_deny": join_deny(&text(&base, "join_deny")),
                    "special": text(&base, "spcl_cnd"),
                    "maturity": text(&base, "mtrt_int"),
                    "note": text(&base, "etc_note"),
                    "limit": limit.map(|v| format!("{}원", fmt_num(v, 0))),
                    // Limits of 1억원 and up do not matter to most readers.
                    "short_limit": limit.filter(|v| *v < 100_000_000.0).map(short_won),
                    "join_note": join_note(&text(&base, "join_member")),
                    "rates": rates.iter().map(|r| json!({
                        "term": r.term, "max": pct(r.max), "base": r.base.map(pct), "kind": r.kind,
                    })).collect::<Vec<_>>(),
                    "data": rates.iter().map(|r| json!([r.term, r.max, r.compound, r.base])).collect::<Vec<_>>(),
                    "twelve": twelve_view,
                    "interest": interest,
                    "payable": payable,
                    "payable_text": payable.map(short_won),
                    "capped": paid < amount,
                }),
            ))
        })
        .collect();
    // Products without a 12-month rate go last; the page hides them until another term is chosen.
    products.sort_by(|(a, _), (b, _)| match (a, b) {
        (Some(a), Some(b)) => b.by_base(a),
        _ => b.is_some().cmp(&a.is_some()),
    });
    let count = products.len();
    let top_max = products
        .iter()
        .filter_map(|(r, p)| Some((r.as_ref()?.max, p)))
        .reduce(|best, p| if p.0 > best.0 { p } else { best })
        .map(|(max, p)| json!({"company": p["company"], "name": p["name"], "max": pct(max)}));
    let groups: Vec<Value> = [(BANK, "bank"), (SAVINGS_BANK, "savings-bank")]
        .iter()
        .map(|(code, id)| {
            let (ranked, rest): (Vec<_>, Vec<_>) = products.iter().filter(|p| p.1["group_code"] == *code).partition(|p| p.0.is_some());
            json!({
                "id": id,
                "label": group_label(code),
                "best": ranked.first().map(|p| &p.1),
                "ranked": ranked.len(),
                "products": ranked.iter().chain(&rest).map(|p| &p.1).collect::<Vec<_>>(),
            })
        })
        .collect();
    render(
        app,
        &req,
        "product-rates.html",
        json!({
            "page": {"kind": page.kind, "title": page.title, "installment": page.installment, "route": page.route},
            "groups": groups,
            "count": count,
            "top_max": top_max,
            "short_rows": SHORT_ROWS,
            "month": month_text(&month),
            "fetched_at": fetched_at,
            "amount": amount,
            "amount_text": fmt_num(amount, 0),
            "terms": TERMS,
            "tax": TAX_RATE,
            "has_key": !app.config.finlife_api_key.is_empty(),
        }),
    )
    .await
}

pub struct LoanPage {
    pub kind: &'static str,
    pub route: &'static str,
    pub title: &'static str,
}

pub static MORTGAGE: LoanPage = LoanPage { kind: "mortgage", route: "mortgage_rates", title: "주택담보대출" };
pub static RENT: LoanPage = LoanPage { kind: "rent", route: "jeonse_loan_rates", title: "전세자금대출" };
pub static CREDIT: LoanPage = LoanPage { kind: "credit", route: "credit_loan_rates", title: "개인신용대출" };

/// Credit score bands of the credit loan disclosure (field, label).
pub const CREDIT_BANDS: &[(&str, &str)] = &[
    ("crdt_grad_1", "900점 초과"),
    ("crdt_grad_4", "801~900점"),
    ("crdt_grad_5", "701~800점"),
    ("crdt_grad_6", "601~700점"),
    ("crdt_grad_10", "501~600점"),
    ("crdt_grad_11", "401~500점"),
    ("crdt_grad_12", "301~400점"),
    ("crdt_grad_13", "300점 이하"),
    ("crdt_grad_avg", "평균"),
];

fn opt_pct(v: Option<f64>) -> Option<String> {
    v.filter(|x| *x > 0.0).map(pct)
}

/// One secured/jeonse loan product: its range and option lines.
pub fn loan_view(options: &[Value]) -> Option<(f64, Value)> {
    let mut lines = Vec::new();
    let (mut lo, mut hi, mut avg) = (f64::MAX, f64::MIN, f64::MAX);
    for o in options {
        let (min, max, a) = (number(o.get("lend_rate_min")), number(o.get("lend_rate_max")), number(o.get("lend_rate_avg")));
        if let Some(m) = min.filter(|v| *v > 0.0) {
            lo = lo.min(m);
        }
        if let Some(m) = max.filter(|v| *v > 0.0) {
            hi = hi.max(m);
        }
        if let Some(m) = a.filter(|v| *v > 0.0) {
            avg = avg.min(m);
        }
        let label: Vec<String> =
            ["mrtg_type_nm", "rpay_type_nm", "lend_rate_type_nm"].iter().map(|k| text(o, k)).filter(|s| !s.is_empty()).collect();
        lines.push(json!({"label": label.join(" · "), "min": opt_pct(min), "max": opt_pct(max), "avg": opt_pct(a)}));
    }
    if lo == f64::MAX {
        return None;
    }
    Some((
        lo,
        json!({
            "min": pct(lo),
            "max": (hi > f64::MIN).then(|| pct(hi)),
            "avg": (avg < f64::MAX).then(|| pct(avg)),
            "options": lines,
        }),
    ))
}

/// Credit loan product: the 대출금리 (type A) row by score band.
pub fn credit_view(options: &[Value]) -> Option<(f64, Value)> {
    let row = options.iter().find(|o| text(o, "crdt_lend_rate_type") == "A")?;
    let bands: Vec<Option<String>> = CREDIT_BANDS.iter().map(|(k, _)| opt_pct(number(row.get(*k)))).collect();
    let sort = number(row.get("crdt_grad_avg")).filter(|v| *v > 0.0).or_else(|| number(row.get("crdt_grad_1")))?;
    Some((sort, json!({"bands": bands})))
}

pub async fn loans(app: &Shared, req: Req, page: &LoanPage) -> HandlerResult {
    let (rows, fetched_at) = load(&app.db, page.kind).await?;
    let mut month = String::new();
    let mut products: Vec<(f64, Value)> = rows
        .into_iter()
        .filter_map(|(_, company_code, company, name, disclosed, base, options)| {
            let base: Value = serde_json::from_str(&base).ok()?;
            let options: Vec<Value> = serde_json::from_str(&options).ok()?;
            let (sort, mut view) = if page.kind == "credit" { credit_view(&options)? } else { loan_view(&options)? };
            month = month.clone().max(disclosed);
            let extra = json!({
                "company_code": company_code,
                "company": company,
                "name": name,
                "join_way": text(&base, "join_way"),
                "product_type": text(&base, "crdt_prdt_type_nm"),
                "cb": text(&base, "cb_name"),
                "limit": text(&base, "loan_lmt"),
                "fee": text(&base, "erly_rpay_fee"),
                "overdue": text(&base, "dly_rate"),
                "expense": text(&base, "loan_inci_expn"),
            });
            if let (Some(v), Some(e)) = (view.as_object_mut(), extra.as_object()) {
                v.extend(e.clone());
            }
            Some((sort, view))
        })
        .collect();
    products.sort_by(|a, b| a.0.total_cmp(&b.0));
    let count = products.len();
    let products: Vec<Value> = products.into_iter().map(|p| p.1).collect();
    let others: Vec<Value> = [&MORTGAGE, &RENT, &CREDIT]
        .iter()
        .filter(|p| p.kind != page.kind)
        .map(|p| json!({"title": p.title, "url": crate::routes::reverse(p.route, &[]).unwrap_or_default()}))
        .collect();
    render(
        app,
        &req,
        "loan-rates.html",
        json!({
            "page": {"kind": page.kind, "title": page.title, "route": page.route},
            "products": products,
            "count": count,
            "bands": CREDIT_BANDS.iter().map(|b| b.1).collect::<Vec<_>>(),
            "others": others,
            "month": month_text(&month),
            "fetched_at": fetched_at,
            "has_key": !app.config.finlife_api_key.is_empty(),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_interest() {
        assert_eq!(lump_interest(10_000_000.0, 3.0, 12, false).round(), 300_000.0);
        assert_eq!(lump_interest(10_000_000.0, 3.0, 12, true).round(), 304_160.0);
        // 월 50만원, 연 3%, 12개월 단리: 500000 * 0.0025 * 78 = 97,500
        assert_eq!(installment_interest(500_000.0, 3.0, 12, false).round(), 97_500.0);
        assert!(installment_interest(500_000.0, 3.0, 12, true) > 97_500.0);
    }

    #[test]
    fn puts_best_base_rate_first_per_term() {
        let options = vec![
            json!({"save_trm": "12", "intr_rate": 2.8, "intr_rate2": 3.9, "intr_rate_type": "S", "intr_rate_type_nm": "단리"}),
            json!({"save_trm": "12", "intr_rate": 2.9, "intr_rate2": 3.3, "intr_rate_type": "M", "intr_rate_type_nm": "복리"}),
            json!({"save_trm": "12", "intr_rate": 2.9, "intr_rate2": 3.0, "intr_rate_type": "S", "intr_rate_type_nm": "단리"}),
            json!({"save_trm": "6", "intr_rate": 2.5, "intr_rate2": null, "intr_rate_type": "S", "intr_rate_type_nm": "단리"}),
            json!({"save_trm": "x", "intr_rate": 9.0}),
        ];
        let rates = term_rates(&options);
        let got: Vec<_> = rates.iter().map(|r| (r.term, r.base, r.max)).collect();
        assert_eq!(got, [(6, Some(2.5), 2.5), (12, Some(2.9), 3.3), (12, Some(2.8), 3.9)]);
        assert!(rates[1].compound);
        // One option that is best on both counts is listed once.
        assert_eq!(term_rates(&options[1..3]).len(), 1);
    }

    #[test]
    fn shortens_limits_and_join_conditions() {
        assert_eq!(short_won(300_000.0), "30만원");
        assert_eq!(short_won(5_000.0), "5,000원");
        assert_eq!(short_won(100_000_000.0), "1억원");
        for anyone in ["", "제한없음", "-제한없음", "제한없음 (단,비거주 외국인 제외)", "실명의 개인", "누구나 가입가능"]
        {
            assert_eq!(join_note(anyone), None, "{anyone}");
        }
        assert_eq!(join_note("반려동물 양육중인\n개인고객").as_deref(), Some("반려동물 양육중인 개인고객"));
        assert_eq!(join_note("개인 (만 7세 이하 미성년자)").as_deref(), Some("개인 (만 7세 이하 미성년자)"));
        assert_eq!(join_note(&"가".repeat(60)).unwrap().chars().count(), 41);
    }

    #[test]
    fn leaves_daily_limits_out_of_monthly_payments() {
        let daily = "초입금 일 1천원 이상 10만원 이하 자유롭게 저축";
        assert_eq!(payable_limit(Some(100_000.0), daily, true), None);
        assert_eq!(payable_limit(Some(200_000.0), "월 가입한도 : 20만원, 가입일 1년 이내", true), Some(200_000.0));
        assert_eq!(payable_limit(Some(5_000_000.0), daily, false), Some(5_000_000.0));
        assert_eq!(payable_limit(None, "", true), None);
    }

    #[test]
    fn summarizes_loans() {
        let options = vec![
            json!({"mrtg_type_nm": "아파트", "rpay_type_nm": "분할상환방식", "lend_rate_type_nm": "변동금리", "lend_rate_min": 3.9, "lend_rate_max": 5.4, "lend_rate_avg": 4.3}),
            json!({"mrtg_type_nm": "아파트", "rpay_type_nm": "분할상환방식", "lend_rate_type_nm": "고정금리", "lend_rate_min": 3.7, "lend_rate_max": 5.1, "lend_rate_avg": null}),
        ];
        let (sort, view) = loan_view(&options).unwrap();
        assert_eq!(sort, 3.7);
        assert_eq!(view["min"], "3.70%");
        assert_eq!(view["max"], "5.40%");
        assert_eq!(view["avg"], "4.30%");
        assert_eq!(view["options"][0]["label"], "아파트 · 분할상환방식 · 변동금리");
        let credit = vec![
            json!({"crdt_lend_rate_type": "B", "crdt_grad_1": 3.0}),
            json!({"crdt_lend_rate_type": "A", "crdt_grad_1": 4.5, "crdt_grad_4": 5.1, "crdt_grad_avg": 5.9}),
        ];
        let (sort, view) = credit_view(&credit).unwrap();
        assert_eq!(sort, 5.9);
        assert_eq!(view["bands"][0], "4.50%");
        assert!(view["bands"][2].is_null());
    }
}
