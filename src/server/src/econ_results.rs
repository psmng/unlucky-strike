//! What a finance calendar event brought: the figures stored by
//! `jobs::econ_results` in `projects_econ_result`, and their Korean text.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::econ_calendar::{Event, Kind};
use crate::fx::{fmt_num, signed};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Outcome {
    /// 한국은행 기준금리 after and before the decision, %.
    Bok { rate: f64, prev: f64 },
    /// Federal funds target range, %, and the change in percentage points
    /// (absent when the statement gives none).
    Fomc { lower: f64, upper: f64, change: Option<f64> },
    /// CPI or PCE prices, %: against a year and a month before. A figure is
    /// absent when a month it needs was never published (October 2025).
    Prices {
        yoy: Option<f64>,
        yoy_prev: Option<f64>,
        mom: Option<f64>,
        core_yoy: Option<f64>,
        core_yoy_prev: Option<f64>,
        core_mom: Option<f64>,
    },
    /// Unemployment rate, %, and payroll change, thousands; `_prev` is the
    /// month before as revised in the same report.
    Jobs { unrate: f64, unrate_prev: Option<f64>, payrolls: Option<f64>, payrolls_prev: Option<f64> },
    /// Real GDP growth, %: against the quarter before (seasonally adjusted)
    /// and the year before. `first`: the first estimate, on a second one.
    Gdp { qoq: f64, yoy: Option<f64>, qoq_prev: Option<f64>, first: Option<f64> },
}

/// Main figure and the smaller print after it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub main: String,
    pub note: String,
}

/// "0.25%p 인상", "동결".
fn decision(change: f64) -> String {
    match change {
        c if c > 0.001 => format!("{}%p 인상", fmt_num(c, 2)),
        c if c < -0.001 => format!("{}%p 인하", fmt_num(-c, 2)),
        _ => "동결".into(),
    }
}

/// Payroll change in 만 명, from thousands: "+14.4만 명".
fn payroll_text(thousands: f64) -> String {
    format!("{}만 명", signed(thousands / 10.0, 1))
}

impl Outcome {
    pub fn summary(&self) -> Summary {
        let mut note: Vec<String> = Vec::new();
        let main = match self {
            Outcome::Bok { rate, prev } => {
                note.push(decision(rate - prev));
                format!("연 {}%", fmt_num(*rate, 2))
            }
            Outcome::Fomc { lower, upper, change } => {
                note.extend(change.map(decision));
                format!("연 {}~{}%", fmt_num(*lower, 2), fmt_num(*upper, 2))
            }
            Outcome::Prices { yoy, yoy_prev, mom, core_yoy, core_mom, .. } => {
                let month = mom.map(|m| format!("전월 대비 {}%", signed(m, 1)));
                note.extend(yoy.and(*yoy_prev).map(|p| format!("이전 {}%", fmt_num(p, 1))));
                match (core_yoy, core_mom) {
                    (Some(core), _) => note.push(format!("근원 {}%", fmt_num(*core, 1))),
                    (None, Some(core)) => note.push(format!("근원 전월 대비 {}%", signed(*core, 1))),
                    _ => {}
                }
                match yoy {
                    Some(v) => {
                        note.extend(month);
                        format!("전년 대비 {}%", fmt_num(*v, 1))
                    }
                    None => month.unwrap_or_default(),
                }
            }
            Outcome::Jobs { unrate, unrate_prev, payrolls, payrolls_prev } => {
                let before: Vec<String> = unrate_prev
                    .map(|p| format!("{}%", fmt_num(p, 1)))
                    .into_iter()
                    .chain(payrolls.and(*payrolls_prev).map(payroll_text))
                    .collect();
                if !before.is_empty() {
                    note.push(format!("이전 {}", before.join(", ")));
                }
                let jobs = payrolls.map(|p| format!(", 고용 {}", payroll_text(p))).unwrap_or_default();
                format!("실업률 {}%{jobs}", fmt_num(*unrate, 1))
            }
            Outcome::Gdp { qoq, yoy, qoq_prev, first } => {
                note.extend(first.map(|f| format!("속보 {}%", signed(f, 1))));
                note.extend(qoq_prev.map(|p| format!("이전 분기 {}%", signed(p, 1))));
                note.extend(yoy.map(|y| format!("전년 대비 {}%", signed(y, 1))));
                format!("전기 대비 {}%", signed(*qoq, 1))
            }
        };
        Summary { main, note: note.join(" · ") }
    }
}

pub type Results = HashMap<(String, String), Outcome>;

pub fn of<'a>(results: &'a Results, event: &Event) -> Option<&'a Outcome> {
    results.get(&(event.kind.key().to_string(), event.period.clone()))
}

/// Every stored outcome by (kind, period).
pub async fn load(db: &sqlx::PgPool) -> anyhow::Result<Results> {
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT kind, period, outcome::text FROM projects_econ_result").fetch_all(db).await?;
    // A row this version can't read is left out, not a broken page.
    Ok(rows.into_iter().filter_map(|(kind, period, outcome)| Some(((kind, period), serde_json::from_str(&outcome).ok()?))).collect())
}

/// Page with more on the figures of `kind`: route name.
pub fn detail_route(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Bok => Some("interest_rates"),
        Kind::Fomc => Some("us_interest_rates"),
        Kind::Cpi | Kind::Jobs | Kind::Pce => Some("us_economy"),
        Kind::Gdp => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(o: Outcome) -> (String, String) {
        let s = o.summary();
        (s.main, s.note)
    }

    fn pair(main: &str, note: &str) -> (String, String) {
        (main.into(), note.into())
    }

    #[test]
    fn rate_decisions() {
        assert_eq!(text(Outcome::Bok { rate: 3.25, prev: 3.0 }), pair("연 3.25%", "0.25%p 인상"));
        assert_eq!(text(Outcome::Bok { rate: 3.25, prev: 3.25 }), pair("연 3.25%", "동결"));
        assert_eq!(text(Outcome::Fomc { lower: 3.75, upper: 4.0, change: Some(-0.5) }), pair("연 3.75~4.00%", "0.50%p 인하"));
        assert_eq!(text(Outcome::Fomc { lower: 0.0, upper: 0.25, change: None }), pair("연 0.00~0.25%", ""));
    }

    #[test]
    fn statistics() {
        let prices = |yoy, yoy_prev, core_yoy| Outcome::Prices {
            yoy,
            yoy_prev,
            mom: Some(-0.1),
            core_yoy,
            core_yoy_prev: None,
            core_mom: Some(0.2),
        };
        assert_eq!(text(prices(Some(3.7), Some(3.6), Some(2.9))), pair("전년 대비 3.7%", "이전 3.6% · 근원 2.9% · 전월 대비 -0.1%"));
        assert_eq!(text(prices(None, Some(3.7), None)), pair("전월 대비 -0.1%", "근원 전월 대비 +0.2%"));
        let jobs = Outcome::Jobs { unrate: 4.0, unrate_prev: Some(4.1), payrolls: Some(-6.0), payrolls_prev: Some(144.0) };
        assert_eq!(text(jobs), pair("실업률 4.0%, 고용 -0.6만 명", "이전 4.1%, +14.4만 명"));
        let gdp = Outcome::Gdp { qoq: 1.1, yoy: Some(3.9), qoq_prev: Some(0.6), first: Some(1.0) };
        assert_eq!(text(gdp), pair("전기 대비 +1.1%", "속보 +1.0% · 이전 분기 +0.6% · 전년 대비 +3.9%"));
    }

    #[test]
    fn stored_form_is_stable() {
        let stored = r#"{"type":"bok","rate":3.25,"prev":3.0}"#;
        assert_eq!(serde_json::from_str::<Outcome>(stored).unwrap(), Outcome::Bok { rate: 3.25, prev: 3.0 });
        assert_eq!(serde_json::to_string(&Outcome::Bok { rate: 3.25, prev: 3.0 }).unwrap(), stored);
        // A figure this row lacks reads as absent.
        assert!(serde_json::from_str::<Outcome>(r#"{"type":"gdp","qoq":1.1}"#).is_ok());
    }
}
