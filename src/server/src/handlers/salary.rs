//! 연봉 실수령액 표 and one page per salary ("연봉 4000 실수령액").
//! Pure calculation (no DB, no external API).

use serde_json::json;

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::fx::fmt_num;
use crate::salary::{self, Input, PayView};

/// Monthly paid hours used to turn a monthly wage into an hourly one (주 40시간 + 주휴).
const MONTHLY_HOURS: f64 = 209.0;

fn row(manwon: u32, year: i32) -> serde_json::Value {
    let annual = manwon as f64 * 10000.0;
    let pay: PayView = salary::calculate(salary::rates(year).expect("year"), Input::simple(annual)).into();
    json!({
        "manwon": manwon,
        "label": salary::manwon_label(manwon),
        "url": if salary::has_page(manwon) { Some(salary::page_url(manwon)) } else { None },
        "pay": pay,
    })
}

pub async fn table(app: &Shared, req: Req) -> HandlerResult {
    let year = salary::current_year();
    let next = salary::rates(year + 1).map(|r| r.year);
    let rows: Vec<serde_json::Value> = salary::page_amounts()
        .into_iter()
        .map(|m| {
            let mut r = row(m, year);
            if let Some(n) = next {
                r["next"] = row(m, n)["pay"].clone();
            }
            r
        })
        .collect();
    render(app, &req, "salary-table.html", json!({"year": year, "next_year": next, "rows": rows})).await
}

pub async fn amount(app: &Shared, req: Req) -> HandlerResult {
    let manwon: u32 = req.route.param("manwon").parse().map_err(|_| AppError::NotFound)?;
    if !salary::has_page(manwon) {
        return Err(AppError::NotFound);
    }
    let annual = manwon as f64 * 10000.0;
    let year = salary::current_year();
    let rate = salary::rates(year).expect("year");
    let base = salary::calculate(rate, Input::simple(annual));
    let current: PayView = base.into();

    let years: Vec<serde_json::Value> =
        salary::RATES.iter().map(|r| json!({"year": r.year, "pay": PayView::from(salary::calculate(r, Input::simple(annual)))})).collect();
    let families: Vec<serde_json::Value> =
        [(1, 0, "본인 1명"), (2, 0, "배우자 포함 2명"), (3, 1, "자녀 1명 포함 3명"), (4, 2, "자녀 2명 포함 4명")]
            .iter()
            .map(|(family, children, label)| {
                let p = salary::calculate(rate, Input { family: *family, children: *children, ..Input::simple(annual) });
                json!({"label": label, "children": children, "pay": PayView::from(p)})
            })
            .collect();
    let severance: PayView = salary::calculate(rate, Input { includes_severance: true, ..Input::simple(annual) }).into();
    let no_meal: PayView = salary::calculate(rate, Input { non_taxable: 0.0, ..Input::simple(annual) }).into();

    let amounts = salary::page_amounts();
    let pos = amounts.iter().position(|m| *m == manwon).expect("listed");
    let lo = pos.saturating_sub(5);
    let hi = (pos + 6).min(amounts.len());
    let nearby: Vec<serde_json::Value> = amounts[lo..hi].iter().filter(|m| **m != manwon).map(|m| row(*m, year)).collect();
    let prev = pos.checked_sub(1).map(|i| row(amounts[i], year));
    let next = amounts.get(pos + 1).map(|m| row(*m, year));

    render(
        app,
        &req,
        "salary-amount.html",
        json!({
            "manwon": manwon,
            "label": salary::manwon_label(manwon),
            "annual": fmt_num(annual, 0),
            "year": year,
            "pay": current,
            "net_approx": salary::approx_manwon(base.net),
            "hourly": fmt_num((base.gross / MONTHLY_HOURS).round(), 0),
            "years": years,
            "families": families,
            "severance": severance,
            "no_meal": no_meal,
            "nearby": nearby,
            "prev": prev,
            "next": next,
        }),
    )
    .await
}
