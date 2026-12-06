//! Deposit, savings and loan rate comparison pages from products stored by
//! `jobs::finlife` (FSS "금융상품 한눈에"):
//! /projects/deposit-rates/, /projects/savings-rates/,
//! /projects/mortgage-rates/, /projects/jeonse-loan-rates/,
//! /projects/credit-loan-rates/.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::fx::fmt_num;
use crate::jobs::finlife::{BANK, SAVINGS_BANK};

/// Interest income tax (소득세 14% + 지방소득세 1.4%).
pub const TAX_RATE: f64 = 0.154;
pub const TERMS: &[u32] = &[6, 12, 24, 36];
/// Defaults of the calculators: 1,000만원 lump sum, 월 50만원.
pub const DEPOSIT_AMOUNT: f64 = 10_000_000.0;
pub const MONTHLY_AMOUNT: f64 = 500_000.0;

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

/// Best option for each term: highest preferential rate, then base rate.
pub fn term_rates(options: &[Value]) -> Vec<TermRate> {
    let mut out: Vec<TermRate> = Vec::new();
    for o in options {
        let Ok(term) = text(o, "save_trm").parse::<u32>() else { continue };
        let base = number(o.get("intr_rate"));
        let Some(max) = number(o.get("intr_rate2")).or(base) else { continue };
        let mut kind = text(o, "intr_rate_type_nm");
        let rsrv = text(o, "rsrv_type_nm");
        if !rsrv.is_empty() {
            kind = format!("{rsrv} · {kind}");
        }
        let rate = TermRate { term, base, max, compound: text(o, "intr_rate_type") == "M", kind };
        match out.iter_mut().find(|r| r.term == term) {
            Some(r) if (rate.max, rate.base.unwrap_or(0.0)) > (r.max, r.base.unwrap_or(0.0)) => *r = rate,
            Some(_) => {}
            None => out.push(rate),
        }
    }
    out.sort_by_key(|r| r.term);
    out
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

/// /projects/deposit-rates/ and /projects/savings-rates/.
pub async fn savings(app: &Shared, req: Req, page: &SavingsPage) -> HandlerResult {
    let (rows, fetched_at) = load(&app.db, page.kind).await?;
    let amount = if page.installment { MONTHLY_AMOUNT } else { DEPOSIT_AMOUNT };
    let mut month = String::new();
    let mut products: Vec<(f64, Value)> = rows
        .into_iter()
        .filter_map(|(group, company_code, company, name, disclosed, base, options)| {
            let base: Value = serde_json::from_str(&base).ok()?;
            let options: Vec<Value> = serde_json::from_str(&options).ok()?;
            let rates = term_rates(&options);
            if rates.is_empty() {
                return None;
            }
            month = month.clone().max(disclosed);
            let twelve = rates.iter().find(|r| r.term == 12);
            let interest = twelve.map(|r| {
                let gross = if page.installment {
                    installment_interest(amount, r.max, 12, r.compound)
                } else {
                    lump_interest(amount, r.max, 12, r.compound)
                };
                fmt_num((gross * (1.0 - TAX_RATE)).floor(), 0)
            });
            let sort = twelve.or(rates.last()).map(|r| r.max).unwrap_or(0.0);
            let limit = number(base.get("max_limit")).filter(|v| *v > 0.0).map(|v| format!("{}원", fmt_num(v, 0)));
            Some((
                sort,
                json!({
                    "group": group_label(&group),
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
                    "limit": limit,
                    "rates": rates.iter().map(|r| json!({
                        "term": r.term, "max": pct(r.max), "base": r.base.map(pct), "kind": r.kind,
                    })).collect::<Vec<_>>(),
                    "data": rates.iter().map(|r| json!([r.term, r.max, r.compound, r.base])).collect::<Vec<_>>(),
                    "twelve": twelve.map(|r| json!({"max": pct(r.max), "base": r.base.map(pct), "kind": r.kind})),
                    "interest": interest,
                }),
            ))
        })
        .collect();
    products.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best_bank = products.iter().find(|p| p.1["group_code"] == BANK).map(|p| p.1.clone());
    let best_savings_bank = products.iter().find(|p| p.1["group_code"] == SAVINGS_BANK).map(|p| p.1.clone());
    let count = products.len();
    let products: Vec<Value> = products.into_iter().map(|p| p.1).collect();
    render(
        app,
        &req,
        "product-rates.html",
        json!({
            "page": {"kind": page.kind, "title": page.title, "installment": page.installment, "route": page.route},
            "products": products,
            "count": count,
            "best_bank": best_bank,
            "best_savings_bank": best_savings_bank,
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
    fn picks_best_rate_per_term() {
        let options = vec![
            json!({"save_trm": "12", "intr_rate": 2.8, "intr_rate2": 3.1, "intr_rate_type": "S", "intr_rate_type_nm": "단리"}),
            json!({"save_trm": "12", "intr_rate": 2.9, "intr_rate2": 3.3, "intr_rate_type": "M", "intr_rate_type_nm": "복리"}),
            json!({"save_trm": "6", "intr_rate": 2.5, "intr_rate2": null, "intr_rate_type": "S", "intr_rate_type_nm": "단리"}),
            json!({"save_trm": "x", "intr_rate": 9.0}),
        ];
        let rates = term_rates(&options);
        assert_eq!(rates.len(), 2);
        assert_eq!(rates[0].term, 6);
        assert_eq!(rates[0].max, 2.5);
        assert_eq!(rates[1].max, 3.3);
        assert!(rates[1].compound);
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
