//! /projects/interest-rates/: base and market rates (daily), the government
//! bond yield curve, and bank deposit/loan rates (monthly), from ECOS series
//! stored by `jobs::rates`.

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use rust_decimal::Decimal;
use serde_json::{Value, json};

use crate::app::{HandlerResult, Req, Shared, render};
use crate::fx::{self, fmt_num};
use crate::jobs::rates::{Cycle, RATE_SERIES, RateSeries, month_label};
use crate::util::today_kst;

type Series = Vec<(NaiveDate, f64)>;

/// Line colors for multi-series charts (CSS classes ir-s0..ir-s3).
const LINES: usize = 4;

/// Several series on one time axis in a width x height box, sharing one scale.
pub fn time_lines(series: &[&Series], width: f64, height: f64) -> Option<(Vec<String>, f64, f64, NaiveDate, NaiveDate)> {
    let all: Vec<&(NaiveDate, f64)> = series.iter().flat_map(|s| s.iter()).collect();
    let start = all.iter().map(|p| p.0).min()?;
    let end = all.iter().map(|p| p.0).max()?;
    let lo = all.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let hi = all.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 0.5, hi + 0.5) };
    let days = ((end - start).num_days().max(1)) as f64;
    let lines = series
        .iter()
        .map(|s| {
            s.iter()
                .map(|(d, v)| format!("{:.1},{:.1}", (*d - start).num_days() as f64 / days * width, height - (v - lo) / (hi - lo) * height))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    Some((lines, lo, hi, start, end))
}

/// Value on `date` or the closest earlier observation.
fn on_or_before(series: &Series, date: NaiveDate) -> Option<f64> {
    series.iter().rev().find(|p| p.0 <= date).map(|p| p.1)
}

fn diff(from: Option<f64>, to: f64) -> Option<Value> {
    from.map(|f| {
        let c = fx::change_of(f, to);
        json!({"diff": c.diff, "dir": c.dir})
    })
}

fn chart(names: &[&str], series: &[&Series], unit_note: &str) -> Option<Value> {
    let (lines, lo, hi, start, end) = time_lines(series, 600.0, 200.0)?;
    Some(json!({
        "lines": lines.into_iter().enumerate().map(|(i, points)| json!({"points": points, "name": names[i], "class": format!("ir-s{}", i % LINES)})).collect::<Vec<_>>(),
        "high": fmt_num(hi, 2), "low": fmt_num(lo, 2), "start": start.to_string(), "end": end.to_string(), "note": unit_note,
    }))
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let metrics: Vec<String> = RATE_SERIES.iter().map(RateSeries::metric).collect();
    let rows: Vec<(String, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT metric, observed_on, value FROM projects_macroobservation
         WHERE metric = ANY($1) AND observed_on >= $2 ORDER BY metric, observed_on",
    )
    .bind(&metrics)
    .bind(today - Duration::days(1830))
    .fetch_all(&app.db)
    .await?;
    let mut data: HashMap<&str, Series> = HashMap::new();
    for s in RATE_SERIES {
        let metric = s.metric();
        let cutoff = if s.cycle == Cycle::Daily { today - Duration::days(400) } else { today - Duration::days(1830) };
        let series: Series = rows
            .iter()
            .filter(|r| r.0 == metric && r.1 >= cutoff)
            .filter_map(|r| r.2.to_string().parse::<f64>().ok().map(|v| (r.1, v)))
            .collect();
        data.insert(s.key, series);
    }

    // Daily rates table, grouped.
    let mut daily_groups: Vec<(String, Vec<Value>)> = Vec::new();
    let mut monthly_rows: Vec<Value> = Vec::new();
    let mut latest_daily: Option<NaiveDate> = None;
    let mut latest_month: Option<NaiveDate> = None;
    for s in RATE_SERIES {
        let series = &data[s.key];
        let Some(&(date, value)) = series.last() else {
            if s.cycle == Cycle::Daily {
                push_group(&mut daily_groups, s.group, json!({"name": s.name, "value": null}));
            } else {
                monthly_rows.push(json!({"group": s.group, "name": s.name, "value": null}));
            }
            continue;
        };
        let previous = series.len().checked_sub(2).map(|i| series[i].1);
        match s.cycle {
            Cycle::Daily => {
                latest_daily = latest_daily.max(Some(date));
                let year: Vec<f64> = series.iter().filter(|p| p.0 > date - Duration::days(365)).map(|p| p.1).collect();
                push_group(
                    &mut daily_groups,
                    s.group,
                    json!({
                        "name": s.name, "value": fmt_num(value, 2), "date": date.to_string(),
                        "day": diff(previous, value),
                        "month": diff(on_or_before(series, date - Duration::days(30)).filter(|_| series[0].0 <= date - Duration::days(30)), value),
                        "year": diff(on_or_before(series, date - Duration::days(365)).filter(|_| series[0].0 <= date - Duration::days(365)), value),
                        "high": fmt_num(year.iter().cloned().fold(f64::MIN, f64::max), 2),
                        "low": fmt_num(year.iter().cloned().fold(f64::MAX, f64::min), 2),
                    }),
                );
            }
            Cycle::Monthly => {
                latest_month = latest_month.max(Some(date));
                monthly_rows.push(json!({
                    "group": s.group, "name": s.name, "value": fmt_num(value, 2), "month": month_label(date),
                    "prev": diff(previous, value),
                    "year": diff(on_or_before(series, date - Duration::days(360)).filter(|_| series[0].0 <= date - Duration::days(360)), value),
                }));
            }
        }
    }

    // Government bond yield curve: latest vs about a year earlier.
    let bonds: Vec<&RateSeries> = RATE_SERIES.iter().filter(|s| s.maturity.is_some()).collect();
    let curve_now: Vec<Option<f64>> = bonds.iter().map(|s| data[s.key].last().map(|p| p.1)).collect();
    let curve_then: Vec<Option<f64>> = bonds
        .iter()
        .map(|s| {
            let series = &data[s.key];
            series.last().and_then(|l| on_or_before(series, l.0 - Duration::days(365)).filter(|_| series[0].0 <= l.0 - Duration::days(365)))
        })
        .collect();
    let curve = if curve_now.iter().all(Option::is_some) {
        let values: Vec<f64> = curve_now.iter().chain(curve_then.iter()).flatten().copied().collect();
        let lo = values.iter().cloned().fold(f64::MAX, f64::min) - 0.1;
        let hi = values.iter().cloned().fold(f64::MIN, f64::max) + 0.1;
        let step = 600.0 / (bonds.len() - 1) as f64;
        let line = |vals: &[Option<f64>]| -> Option<String> {
            vals.iter()
                .enumerate()
                .map(|(i, v)| v.map(|v| format!("{:.1},{:.1}", i as f64 * step, 200.0 - (v - lo) / (hi - lo) * 200.0)))
                .collect::<Option<Vec<_>>>()
                .map(|p| p.join(" "))
        };
        Some(json!({
            "now": line(&curve_now), "then": line(&curve_then),
            "labels": bonds.iter().enumerate().map(|(i, s)| json!({"x": i as f64 * step, "label": format!("{}년", s.maturity.unwrap()), "value": curve_now[i].map(|v| fmt_num(v, 2))})).collect::<Vec<_>>(),
            "high": fmt_num(hi, 2), "low": fmt_num(lo, 2),
        }))
    } else {
        None
    };

    let last_year = |key: &str| -> Series { data[key].iter().filter(|p| p.0 > today - Duration::days(365)).copied().collect() };
    let (base, ktb3, ktb10) = (last_year("base"), last_year("ktb3"), last_year("ktb10"));
    let base_chart = chart(&["기준금리", "국고채 3년", "국고채 10년"], &[&base, &ktb3, &ktb10], "최근 1년, 연 %");
    let bank_chart = chart(
        &["정기예금", "주택담보대출", "일반신용대출"],
        &[&data["deposit"], &data["mortgage"], &data["credit"]],
        "최근 5년, 신규 취급액 기준 연 %",
    );
    let base_rate = data["base"].last().map(|p| fmt_num(p.1, 2));
    render(
        app,
        &req,
        "interest-rates.html",
        json!({
            "daily_groups": daily_groups.into_iter().map(|(g, rows)| json!({"name": g, "rows": rows})).collect::<Vec<_>>(),
            "monthly_rows": monthly_rows,
            "latest_daily": latest_daily.map(|d| d.to_string()),
            "latest_month": latest_month.map(month_label),
            "curve": curve,
            "base_chart": base_chart,
            "bank_chart": bank_chart,
            "base_rate": base_rate,
            "has_data": latest_daily.is_some() || latest_month.is_some(),
            "has_key": !app.config.ecos_api_key.is_empty(),
        }),
    )
    .await
}

fn push_group(groups: &mut Vec<(String, Vec<Value>)>, group: &str, row: Value) {
    match groups.iter_mut().find(|(g, _)| g == group) {
        Some((_, rows)) => rows.push(row),
        None => groups.push((group.to_string(), vec![row])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_lines_on_one_time_axis() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let a: Series = vec![(d("2026-01-01"), 3.0), (d("2026-01-11"), 2.0)];
        let b: Series = vec![(d("2026-01-06"), 4.0)];
        let (lines, lo, hi, start, end) = time_lines(&[&a, &b], 100.0, 10.0).unwrap();
        assert_eq!(lines[0], "0.0,5.0 100.0,10.0");
        assert_eq!(lines[1], "50.0,0.0");
        assert_eq!((lo, hi, start, end), (2.0, 4.0, d("2026-01-01"), d("2026-01-11")));
        assert!(time_lines(&[], 1.0, 1.0).is_none());
    }
}
