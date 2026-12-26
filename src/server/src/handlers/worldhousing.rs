//! /projects/world-house-prices/ 세계 집값 상승률 순위: real and nominal house
//! prices of 57 countries and household debt of 43, from BIS series stored by
//! `jobs::world`.
//!
//! Countries publish at different speeds, so each ranking uses the newest
//! quarter that nearly all of them have ([`world::common_date`]); a newer
//! Korean value is given beside it.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};

use crate::app::{HandlerResult, Req, Shared, render};
use crate::fx::{fmt_num, signed};
use crate::handlers::markets::load_series;
use crate::handlers::rates::chart;
use crate::util::today_kst;
use crate::world::{self, Area, Series, change_at, value_at, years_before};

const EVER: NaiveDate = NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
/// Lines of both charts.
const LINES: &[(&str, &str)] = &[("KR", "한국"), ("US", "미국"), ("JP", "일본"), ("CN", "중국")];
/// Base year of the BIS index, so every line starts near 100.
const PRICE_CHART_SINCE: NaiveDate = NaiveDate::from_ymd_opt(2010, 1, 1).unwrap();
const DEBT_CHART_SINCE: NaiveDate = NaiveDate::from_ymd_opt(2006, 1, 1).unwrap();

fn quarter(d: NaiveDate) -> String {
    format!("{}년 {}분기", d.year(), d.month0() / 3 + 1)
}

/// Signed change with one decimal and its direction, which follows the text.
fn change(value: f64, unit: &str) -> Value {
    let text = signed(value, 1);
    let dir = match text.as_bytes()[0] {
        b'+' => "up",
        b'-' => "down",
        _ => "flat",
    };
    json!({"text": format!("{text}{unit}"), "dir": dir})
}

fn percent(value: Option<f64>) -> Value {
    value.map(|v| change(v, "%")).unwrap_or_default()
}

/// Highest value up to `date`, the latest of equal ones.
fn peak(series: &Series, date: NaiveDate) -> Option<(NaiveDate, f64)> {
    series.iter().filter(|p| p.0 <= date).copied().reduce(|best, p| if p.1 >= best.1 { p } else { best })
}

fn lines(data: &HashMap<String, Series>, metric: fn(&str) -> String, since: NaiveDate, note: &str) -> Option<Value> {
    let cut: Vec<(&str, Series)> = LINES
        .iter()
        .filter_map(|(code, name)| Some((*name, data.get(&metric(code))?.iter().filter(|p| p.0 >= since).copied().collect::<Series>())))
        .filter(|l| !l.1.is_empty())
        .collect();
    let names: Vec<&str> = cut.iter().map(|l| l.0).collect();
    let series: Vec<&Series> = cut.iter().map(|l| &l.1).collect();
    let dates = || series.iter().flat_map(|s| s.iter().map(|p| p.0));
    let (start, end) = (dates().min()?, dates().max()?);
    let mut view = chart(&names, &series, note)?;
    view["start"] = json!(quarter(start));
    view["end"] = json!(quarter(end));
    Some(view)
}

/// Rows with their rank (equal values share one) by `value`, highest first.
fn ranked<T>(mut rows: Vec<T>, value: impl Fn(&T) -> f64) -> Vec<(usize, T)> {
    rows.sort_by(|a, b| value(b).total_cmp(&value(a)));
    let values: Vec<f64> = rows.iter().map(&value).collect();
    rows.into_iter().zip(&values).map(|(row, v)| (values.iter().filter(|o| *o > v).count() + 1, row)).collect()
}

/// Countries by the real price change in a year.
fn house_prices(data: &HashMap<String, Series>) -> Option<Value> {
    let empty = Series::new();
    let real = |a: &Area| data.get(&world::real_house_metric(a.code)).unwrap_or(&empty);
    let nominal = |a: &Area| data.get(&world::nominal_house_metric(a.code)).unwrap_or(&empty);
    let date = world::common_date(world::house_price_areas().map(real))?;
    let rows: Vec<(&Area, f64)> = world::house_price_areas().filter_map(|a| Some((a, change_at(real(a), date, 1)?))).collect();
    let count = rows.len();
    let table: Vec<Value> = ranked(rows, |r| r.1)
        .into_iter()
        .map(|(rank, (area, year))| {
            let top = peak(real(area), date);
            let from_peak = top.zip(value_at(real(area), date)).map(|((_, top), now)| (now / top - 1.0) * 100.0);
            json!({
                "rank": rank, "code": area.code, "country": area.country,
                "real1": change(year, "%"),
                "nominal1": percent(change_at(nominal(area), date, 1)),
                "real5": percent(change_at(real(area), date, 5)),
                "real10": percent(change_at(real(area), date, 10)),
                "from_peak": percent(from_peak),
                "peak": top.map(|p| quarter(p.0)), "at_peak": top.is_some_and(|p| p.0 == date),
            })
        })
        .collect();
    let korea = world::area("KR").map(real)?;
    let newer = korea.last().filter(|p| p.0 > date).and_then(|p| {
        let nominal = world::area("KR").and_then(|a| change_at(nominal(a), p.0, 1));
        Some(json!({"quarter": quarter(p.0), "real1": change(change_at(korea, p.0, 1)?, "%"), "nominal1": percent(nominal)}))
    });
    Some(json!({
        "quarter": quarter(date), "count": count,
        "korea": table.iter().find(|r| r["code"] == "KR"), "korea_newer": newer,
        "chart": lines(data, world::real_house_metric, PRICE_CHART_SINCE, "2010년 = 100, 물가 반영"),
        "table": table,
    }))
}

/// Countries by household debt in percent of GDP.
fn household_debt(data: &HashMap<String, Series>) -> Option<Value> {
    let empty = Series::new();
    let debt = |code: &str| data.get(&world::debt_metric(code)).unwrap_or(&empty);
    let date = world::common_date(world::DEBT_AREAS.iter().map(|c| debt(c.0)))?;
    let rows: Vec<(&Area, f64)> = world::DEBT_AREAS.iter().filter_map(|c| Some((world::area(c.0)?, value_at(debt(c.0), date)?))).collect();
    let count = rows.len();
    let sources: Vec<String> = world::DEBT_AREAS.iter().filter_map(|c| Some(format!("{}({})", world::area(c.0)?.country, c.1))).collect();
    let points = |code: &str, now: f64, years: i32| -> Value {
        let then = years_before(date, years).and_then(|d| value_at(debt(code), d));
        then.map(|t| change(now - t, "%p")).unwrap_or_default()
    };
    let table: Vec<Value> = ranked(rows, |r| r.1)
        .into_iter()
        .map(|(rank, (area, now))| {
            let top = peak(debt(area.code), date);
            json!({
                "rank": rank, "code": area.code, "country": area.country, "value": format!("{}%", fmt_num(now, 1)),
                "y1": points(area.code, now, 1), "y5": points(area.code, now, 5),
                "peak": top.map(|p| format!("{}%", fmt_num(p.1, 1))), "peak_quarter": top.map(|p| quarter(p.0)),
            })
        })
        .collect();
    Some(json!({
        "quarter": quarter(date), "count": count,
        "korea": table.iter().find(|r| r["code"] == "KR"),
        "sources": sources,
        "chart": lines(data, world::debt_metric, DEBT_CHART_SINCE, "국내총생산(GDP) 대비 %"),
        "table": table,
    }))
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    // 19,000 rows that change a few times a year.
    static PAGE: crate::util::TtlCache<NaiveDate, Value> = crate::util::TtlCache::new(std::time::Duration::from_secs(600));
    let load = || async {
        let prices = world::house_price_areas().flat_map(|a| [world::real_house_metric(a.code), world::nominal_house_metric(a.code)]);
        let metrics: Vec<String> = prices.chain(world::DEBT_AREAS.iter().map(|a| world::debt_metric(a.0))).collect();
        let names: Vec<&str> = metrics.iter().map(String::as_str).collect();
        let data = load_series(&app.db, &names, EVER).await?;
        Ok(json!({"prices": house_prices(&data), "debt": household_debt(&data)}))
    };
    let data: Arc<Value> = PAGE.get_or_load(today_kst(), load).await?;
    render(app, &req, "world-house-prices.html", json!({"prices": data["prices"], "debt": data["debt"]})).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(year: i32, quarter: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, quarter * 3 - 2, 1).unwrap()
    }

    /// Quarters from 2015-Q1 to `end`; each value from its place in the list.
    fn quarterly(end: NaiveDate, value: impl Fn(i32) -> f64) -> Series {
        (0..).map(|i| (q(2015 + i / 4, i as u32 % 4 + 1), value(i))).take_while(|p| p.0 <= end).collect()
    }

    #[test]
    fn prices_rank_the_quarter_most_countries_have() {
        let end = q(2026, 2);
        let mut data: HashMap<String, Series> = HashMap::new();
        for (i, area) in world::house_price_areas().enumerate() {
            // Korea falls 1% a year after a peak and is a quarter ahead.
            let series = match area.code {
                "KR" => quarterly(q(2026, 3), |n| if n <= 28 { 100.0 } else { 100.0 * 0.99_f64.powf(f64::from(n - 28) / 4.0) }),
                _ => quarterly(end, |n| 100.0 + f64::from(n) * (0.1 + i as f64 / 100.0)),
            };
            data.insert(world::nominal_house_metric(area.code), series.clone());
            data.insert(world::real_house_metric(area.code), series);
        }
        let view = house_prices(&data).unwrap();
        assert_eq!((view["quarter"].as_str(), view["count"].as_u64()), (Some("2026년 2분기"), Some(57)));
        let korea = &view["korea"];
        assert_eq!((korea["rank"].as_u64(), korea["real1"]["text"].as_str()), (Some(57), Some("-1.0%")));
        assert_eq!((korea["peak"].as_str(), korea["at_peak"].as_bool()), (Some("2022년 1분기"), Some(false)));
        assert_eq!(korea["from_peak"]["dir"], "down");
        assert_eq!(view["korea_newer"]["quarter"], "2026년 3분기");
        assert_eq!(view["table"][0]["from_peak"]["text"], "0.0%");
        assert_eq!(view["chart"]["lines"].as_array().unwrap().len(), 4);
        assert_eq!((view["chart"]["start"].as_str(), view["chart"]["end"].as_str()), (Some("2015년 1분기"), Some("2026년 3분기")));
        assert!(house_prices(&HashMap::new()).is_none());
    }

    #[test]
    fn debt_changes_are_in_points() {
        let end = q(2026, 2);
        let data = HashMap::from([
            ("hhd_kr".to_string(), quarterly(end, |n| 126.0 - f64::from(n))),
            ("hhd_us".to_string(), quarterly(end, |_| 67.0)),
            ("hhd_ch".to_string(), quarterly(end, |n| 80.0 + f64::from(n))),
        ]);
        let view = household_debt(&data).unwrap();
        assert_eq!((view["count"].as_u64(), view["korea"]["rank"].as_u64()), (Some(3), Some(2)));
        assert_eq!((view["korea"]["value"].as_str(), view["korea"]["y1"]["text"].as_str()), (Some("81.0%"), Some("-4.0%p")));
        assert_eq!((view["korea"]["peak"].as_str(), view["korea"]["peak_quarter"].as_str()), (Some("126.0%"), Some("2015년 1분기")));
        assert_eq!(view["table"][2]["y5"]["dir"], "flat");
    }

    #[test]
    fn equal_values_share_a_rank() {
        let ranks: Vec<usize> = ranked(vec![1.0, 3.0, 3.0, 2.0], |v| *v).into_iter().map(|r| r.0).collect();
        assert_eq!(ranks, [1, 1, 3, 4]);
    }
}
