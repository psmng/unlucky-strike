//! /projects/interest-rates/: base and market rates (daily), the government
//! bond yield curve, and bank deposit/loan rates (monthly), from ECOS series
//! stored by `jobs::rates`; /projects/us-interest-rates/: US policy and
//! Treasury rates from FRED (`jobs::markets`).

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

pub fn chart(names: &[&str], series: &[&Series], unit_note: &str) -> Option<Value> {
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
        match s.cycle {
            Cycle::Daily => {
                latest_daily = latest_daily.max(Some(date));
                push_group(&mut daily_groups, s.group, daily_row(s.name, series));
            }
            Cycle::Monthly => {
                let previous = series.len().checked_sub(2).map(|i| series[i].1);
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
    let curve_then: Vec<Option<f64>> = bonds.iter().map(|s| year_ago(&data[s.key])).collect();
    let labels: Vec<String> = bonds.iter().map(|s| format!("{}년", s.maturity.unwrap())).collect();
    let curve = curve_view(&labels, &curve_now, &curve_then);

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

/// Row of a daily rate table: latest value, day/month/year changes and the
/// 52-week range. `series` must not be empty.
fn daily_row(name: &str, series: &Series) -> Value {
    let (date, value) = *series.last().expect("non-empty series");
    let previous = series.len().checked_sub(2).map(|i| series[i].1);
    let ago = |days: i64| on_or_before(series, date - Duration::days(days)).filter(|_| series[0].0 <= date - Duration::days(days));
    let year: Vec<f64> = series.iter().filter(|p| p.0 > date - Duration::days(365)).map(|p| p.1).collect();
    json!({
        "name": name, "value": fmt_num(value, 2), "date": date.to_string(),
        "day": diff(previous, value),
        "month": diff(ago(30), value),
        "year": diff(ago(365), value),
        "high": fmt_num(year.iter().cloned().fold(f64::MIN, f64::max), 2),
        "low": fmt_num(year.iter().cloned().fold(f64::MAX, f64::min), 2),
    })
}

/// Yield curve over maturities: the latest values and about a year earlier
/// (dashed, when every point has data). None unless every maturity has data.
fn curve_view(labels: &[String], now: &[Option<f64>], then: &[Option<f64>]) -> Option<Value> {
    if labels.len() < 2 || !now.iter().all(Option::is_some) {
        return None;
    }
    let values: Vec<f64> = now.iter().chain(then.iter()).flatten().copied().collect();
    let lo = values.iter().cloned().fold(f64::MAX, f64::min) - 0.1;
    let hi = values.iter().cloned().fold(f64::MIN, f64::max) + 0.1;
    let step = 600.0 / (labels.len() - 1) as f64;
    let line = |vals: &[Option<f64>]| -> Option<String> {
        vals.iter()
            .enumerate()
            .map(|(i, v)| v.map(|v| format!("{:.1},{:.1}", i as f64 * step, 200.0 - (v - lo) / (hi - lo) * 200.0)))
            .collect::<Option<Vec<_>>>()
            .map(|p| p.join(" "))
    };
    Some(json!({
        "now": line(now), "then": line(then),
        "labels": labels.iter().enumerate().map(|(i, l)| json!({"x": i as f64 * step, "label": l, "value": now[i].map(|v| fmt_num(v, 2))})).collect::<Vec<_>>(),
        "high": fmt_num(hi, 2), "low": fmt_num(lo, 2),
    }))
}

/// Value about a year before the series' latest point, if the series goes back that far.
fn year_ago(series: &Series) -> Option<f64> {
    let last = series.last()?;
    on_or_before(series, last.0 - Duration::days(365)).filter(|_| series[0].0 <= last.0 - Duration::days(365))
}

/// US series on /projects/us-interest-rates/: (metric, name, group, maturity label).
pub const US_SERIES: &[(&str, &str, &str, Option<&str>)] = &[
    ("us_fed_upper", "기준금리 목표 상단", "정책금리", None),
    ("us_fed_lower", "기준금리 목표 하단", "정책금리", None),
    ("us_effr", "실효 연방기금금리", "정책금리", None),
    ("us_t3m", "국채 3개월", "미국 국채", Some("3개월")),
    ("us_t1y", "국채 1년", "미국 국채", Some("1년")),
    ("us_t2y", "국채 2년", "미국 국채", Some("2년")),
    ("us_t5y", "국채 5년", "미국 국채", Some("5년")),
    ("us_t10y", "국채 10년", "미국 국채", Some("10년")),
    ("us_t30y", "국채 30년", "미국 국채", Some("30년")),
];

/// a - b for two series, on the dates both have.
fn spread(a: &Series, b: &Series) -> Series {
    let other: HashMap<NaiveDate, f64> = b.iter().copied().collect();
    a.iter().filter_map(|(d, v)| other.get(d).map(|w| (*d, ((v - w) * 100.0).round() / 100.0))).collect()
}

/// a - b where b is carried forward to a's dates (policy rates change rarely
/// and are published on different days in each country).
fn spread_carried(a: &Series, b: &Series) -> Series {
    a.iter().filter_map(|(d, v)| on_or_before(b, *d).map(|w| (*d, ((v - w) * 100.0).round() / 100.0))).collect()
}

/// /projects/us-interest-rates/: Fed target range, Treasury yields and
/// curve, the 10y-2y spread and the Korea-US base rate gap, from FRED series
/// stored by `jobs::markets`.
pub async fn us_page(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let mut metrics: Vec<String> = US_SERIES.iter().map(|s| s.0.to_string()).collect();
    metrics.push("ir_base".into());
    let rows: Vec<(String, NaiveDate, Decimal)> = sqlx::query_as(
        "SELECT metric, observed_on, value FROM projects_macroobservation
         WHERE metric = ANY($1) AND observed_on >= $2 ORDER BY metric, observed_on",
    )
    .bind(&metrics)
    .bind(today - Duration::days(400))
    .fetch_all(&app.db)
    .await?;
    let mut data: HashMap<String, Series> = metrics.iter().map(|m| (m.clone(), Vec::new())).collect();
    for (metric, date, value) in &rows {
        if let (Some(series), Ok(v)) = (data.get_mut(metric), value.to_string().parse::<f64>()) {
            series.push((*date, v));
        }
    }

    let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
    let mut latest: Option<NaiveDate> = None;
    for (metric, name, group, _) in US_SERIES {
        let series = &data[*metric];
        if series.is_empty() {
            push_group(&mut groups, group, json!({"name": name, "value": null}));
        } else {
            latest = latest.max(series.last().map(|p| p.0));
            push_group(&mut groups, group, daily_row(name, series));
        }
    }
    let term_spread = spread(&data["us_t10y"], &data["us_t2y"]);
    let korea_gap = spread_carried(&data["ir_base"], &data["us_fed_upper"]);
    for (name, series) in [("장단기 금리차 (10년-2년)", &term_spread), ("한미 기준금리 차 (한국-미국 상단)", &korea_gap)]
    {
        if series.is_empty() {
            push_group(&mut groups, "금리 차", json!({"name": name, "value": null}));
        } else {
            push_group(&mut groups, "금리 차", daily_row(name, series));
        }
    }

    let curve_series: Vec<(&str, &str)> = US_SERIES.iter().filter_map(|(m, _, _, label)| label.map(|l| (*m, l))).collect();
    let labels: Vec<String> = curve_series.iter().map(|(_, l)| l.to_string()).collect();
    let now: Vec<Option<f64>> = curve_series.iter().map(|(m, _)| data[*m].last().map(|p| p.1)).collect();
    let then: Vec<Option<f64>> = curve_series.iter().map(|(m, _)| year_ago(&data[*m])).collect();
    let curve = curve_view(&labels, &now, &then);

    let last_year = |series: &Series| -> Series { series.iter().filter(|p| p.0 > today - Duration::days(365)).copied().collect() };
    let (upper, t2, t10) = (last_year(&data["us_fed_upper"]), last_year(&data["us_t2y"]), last_year(&data["us_t10y"]));
    let trend = chart(&["기준금리 상단", "국채 2년", "국채 10년"], &[&upper, &t2, &t10], "최근 1년, 연 %");
    let (kr, us) = (last_year(&data["ir_base"]), upper.clone());
    let gap_chart = chart(&["한국 기준금리", "미국 기준금리 상단"], &[&kr, &us], "최근 1년, 연 %");

    let value = |m: &str| data[m].last().map(|p| fmt_num(p.1, 2));
    let fed_range = match (value("us_fed_lower"), value("us_fed_upper")) {
        (Some(lo), Some(hi)) => Some(format!("{lo}~{hi}")),
        _ => None,
    };
    render(
        app,
        &req,
        "us-interest-rates.html",
        json!({
            "groups": groups.into_iter().map(|(g, rows)| json!({"name": g, "rows": rows})).collect::<Vec<_>>(),
            "latest": latest.map(|d| d.to_string()),
            "curve": curve,
            "trend_chart": trend,
            "gap_chart": gap_chart,
            "fed_range": fed_range,
            "fed_upper": value("us_fed_upper"),
            "t10": value("us_t10y"),
            "t2": value("us_t2y"),
            "term_spread": term_spread.last().map(|p| fmt_num(p.1, 2)),
            "korea_gap": korea_gap.last().map(|p| fmt_num(p.1, 2)),
            "korea_base": value("ir_base"),
            "has_data": latest.is_some(),
            "has_key": !app.config.fred_api_key.is_empty(),
            "us_macro": crate::handlers::useconomy::compact(&app.db, today).await?,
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

    #[test]
    fn spreads_match_dates_or_carry_forward() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let t10: Series = vec![(d("2026-12-01"), 4.21), (d("2026-12-02"), 4.30)];
        let t2: Series = vec![(d("2026-12-02"), 3.95)];
        assert_eq!(spread(&t10, &t2), vec![(d("2026-12-02"), 0.35)]);
        let kr: Series = vec![(d("2026-11-30"), 2.5), (d("2026-12-03"), 2.5)];
        let us: Series = vec![(d("2026-12-01"), 4.0)];
        assert_eq!(spread_carried(&kr, &us), vec![(d("2026-12-03"), -1.5)]);
    }

    #[test]
    fn curve_needs_every_maturity() {
        let labels = vec!["1년".to_string(), "2년".to_string()];
        assert!(curve_view(&labels, &[Some(3.0), None], &[None, None]).is_none());
        let c = curve_view(&labels, &[Some(3.0), Some(4.0)], &[None, None]).unwrap();
        assert_eq!(c["now"], "0.0,183.3 600.0,16.7");
        assert!(c["then"].is_null());
    }
}
