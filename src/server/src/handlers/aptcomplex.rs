//! /projects/apt-trade/<시군구>/<id>/: one 아파트 단지, from the row the
//! `sync_apt_complexes` job keeps in `projects_aptcomplex` (one read), plus
//! the other complexes of the same 법정동 and of similar price in the
//! district for comparison. Only complexes the job marked `indexed` are
//! indexable; the rest are served with noindex.

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::fx::fmt_num;
use crate::handlers::realestate::{eok, short_sido, successors, won_text};
use crate::jobs::apt_complex::{AreaStat, SALE_MONTHS, Summary, TradePt, YearPt};
use crate::jobs::apt_trade::month_start;
use crate::util::{KST, today_kst};

pub fn url(code: &str, id: i32) -> String {
    crate::routes::reverse("apt_complex", &[code.to_string(), id.to_string()]).unwrap_or_default()
}

/// "은마" -> "은마 아파트", "목동신시가지7단지아파트" unchanged.
pub fn display_name(name: &str) -> String {
    if name.ends_with("아파트") { name.to_string() } else { format!("{name} 아파트") }
}

fn pyeong(area: f64) -> String {
    fmt_num(area / 3.3058, 1)
}

fn num(d: &Decimal) -> f64 {
    d.to_string().parse().unwrap_or(0.0)
}

fn area_key(area: f64) -> i32 {
    area.floor() as i32
}

/// Signed percent change from `old` to `new`, with its direction class.
pub fn change(old: i32, new: i32) -> Option<Value> {
    (old > 0).then(|| {
        let pct = (new - old) as f64 / old as f64 * 100.0;
        let dir = if pct > 0.05 {
            "up"
        } else if pct < -0.05 {
            "down"
        } else {
            "flat"
        };
        let sign = if pct > 0.05 {
            "+"
        } else if pct < -0.05 {
            "-"
        } else {
            ""
        };
        json!({"pct": format!("{sign}{}%", fmt_num(pct.abs(), 1)), "dir": dir, "raw": pct})
    })
}

fn deal(d: &crate::jobs::apt_complex::Deal) -> Value {
    json!({"date": d.d.to_string(), "price": eok(d.p as i64), "won": won_text(d.p as i64), "floor": d.f})
}

/// Chart box: 600 x 240 user units, scaled as a whole (circles stay round).
const W: f64 = 600.0;
const H: f64 = 240.0;

/// A price axis bound rounded to a readable step (만원).
fn axis_step(span: f64) -> f64 {
    let raw = span / 4.0;
    let mag = 10f64.powf(raw.max(1.0).log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag)
}

/// Dates and prices to chart units, the price axis on readable bounds.
struct Axes {
    start: NaiveDate,
    end: NaiveDate,
    lo: f64,
    hi: f64,
}

impl Axes {
    fn new(start: NaiveDate, end: NaiveDate, values: impl Iterator<Item = i32>) -> Axes {
        let (lo, hi) = values.map(f64::from).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let step = axis_step((hi - lo).max(hi * 0.1));
        let (lo, hi) = (((lo / step).floor() * step).max(0.0), (hi / step).ceil() * step);
        Axes { start, end, lo, hi: if hi <= lo { lo + step } else { hi } }
    }

    fn days(&self) -> f64 {
        (self.end - self.start).num_days().max(1) as f64
    }

    fn x(&self, d: NaiveDate) -> String {
        format!("{:.1}", (d - self.start).num_days() as f64 / self.days() * W)
    }

    fn y(&self, v: i32) -> String {
        format!("{:.1}", H - (v as f64 - self.lo) / (self.hi - self.lo) * H)
    }

    fn point(&self, (d, v): (NaiveDate, i32)) -> Value {
        json!({"x": self.x(d), "y": self.y(v)})
    }

    /// Polyline points, or nothing for fewer than two.
    fn line(&self, points: &[(NaiveDate, i32)]) -> String {
        if points.len() < 2 {
            return String::new();
        }
        points.iter().map(|(d, v)| format!("{},{}", self.x(*d), self.y(*v))).collect::<Vec<_>>().join(" ")
    }

    /// The axis labels, to which a chart adds its own fields.
    fn labels(&self) -> Value {
        let middle = self.start + Duration::days((self.days() / 2.0) as i64);
        json!({
            "hi": eok(self.hi as i64),
            "mid": eok(((self.hi + self.lo) / 2.0) as i64),
            "lo": eok(self.lo as i64),
            "start": self.start.format("%Y.%m").to_string(),
            "middle": middle.format("%Y.%m").to_string(),
            "end": self.end.format("%Y.%m").to_string(),
        })
    }
}

/// Scatter of the area's 매매 plus monthly median lines of 매매 and 전세.
pub fn chart(area: &AreaStat, trades: &[TradePt], start: NaiveDate, end: NaiveDate) -> Option<Value> {
    let sales: Vec<(NaiveDate, i32)> =
        trades.iter().filter(|t| !t.c && !t.b && area_key(t.a) == area.key && t.d >= start).map(|t| (t.d, t.p)).collect();
    let mid = |m: NaiveDate| (m + Duration::days(14)).min(end);
    let sale_line: Vec<(NaiveDate, i32)> = area.months.iter().filter_map(|m| m.sp.map(|p| (mid(m.m), p))).collect();
    let jeonse_line: Vec<(NaiveDate, i32)> = area.months.iter().filter_map(|m| m.jp.map(|p| (mid(m.m), p))).collect();
    if sales.len() + jeonse_line.len() < 2 {
        return None;
    }
    let axes = Axes::new(start, end, sales.iter().chain(&jeonse_line).map(|p| p.1));
    let mut chart = axes.labels();
    chart["key"] = json!(area.key);
    chart["dots"] = sales.iter().map(|p| axes.point(*p)).collect();
    chart["single_jeonse"] = json!((jeonse_line.len() == 1).then(|| axes.point(jeonse_line[0])));
    chart["sale_line"] = json!(axes.line(&sale_line));
    chart["jeonse_line"] = json!(axes.line(&jeonse_line));
    chart["sales"] = json!(sales.len());
    chart["has_jeonse"] = json!(!jeonse_line.is_empty());
    Some(chart)
}

/// The long-term prices of an area since `from`: quarterly median lines of
/// 매매 and 전세 with the highest deal marked, and a table by year, newest first. None when the
/// area has no deal older than the last two years.
pub fn history(area: &AreaStat, from: NaiveDate, end: NaiveDate) -> Option<Value> {
    let top = area.top.as_ref()?;
    if area.years.is_empty() {
        return None;
    }
    // A quarter's median sits in its middle, within the chart.
    let middle = |q: i32| NaiveDate::from_ymd_opt(q.div_euclid(4), q.rem_euclid(4) as u32 * 3 + 2, 15).unwrap_or(from).clamp(from, end);
    let points = |quarters: &[(i32, i32)]| -> Vec<(NaiveDate, i32)> { quarters.iter().map(|(q, p)| (middle(*q), *p)).collect() };
    let line = points(&area.quarters);
    let mut jeonse = points(&area.jeonse_quarters);
    jeonse.retain(|p| p.0 >= from);
    let axes = Axes::new(from, end, line.iter().chain(&jeonse).map(|p| p.1).chain([top.p]));
    let mut view = axes.labels();
    view["key"] = json!(area.key);
    view["line"] = json!(axes.line(&line));
    view["dots"] = line.iter().map(|p| axes.point(*p)).collect();
    view["jeonse_line"] = json!(axes.line(&jeonse));
    view["has_jeonse"] = json!(jeonse.len() > 1);
    view["top"] = axes.point((top.d, top.p));
    // A year the stored months cover only in part is not compared with.
    let whole = |y: &YearPt| y.y > from.year() || from.month() == 1;
    let years: Vec<Value> = area
        .years
        .iter()
        .enumerate()
        .map(|(i, y)| {
            let before = i.checked_sub(1).map(|i| &area.years[i]).filter(|b| b.y == y.y - 1 && whole(b));
            // Medians of different floors and conditions: a share outside the
            // range the 전세가율 of a district accepts says nothing.
            let ratio = y.j.map(|j| j as f64 / y.p as f64 * 100.0).filter(|r| (10.0..=150.0).contains(r));
            json!({
                "jeonse": y.j.map(|j| eok(j as i64)), "ratio": ratio.map(|r| format!("{r:.0}%")),
                "year": y.y, "n": y.n, "median": eok(y.p as i64), "high": eok(y.h as i64), "low": eok(y.l as i64),
                "yoy": before.and_then(|b| change(b.p, y.p)),
                "partial": if !whole(y) { Some(format!("{}월부터", from.month())) } else if y.y == end.year() { Some("올해".to_string()) } else { None },
            })
        })
        .rev()
        .collect();
    view["years"] = json!(years);
    if let (Some(first), Some(last)) = (area.years.iter().find(|y| whole(y)), area.years.last())
        && last.y - first.y >= 3
        && let Some(c) = change(first.p, last.p)
    {
        let pct = c["pct"].as_str().unwrap_or("").trim_start_matches(['+', '-']).to_string();
        view["text"] = json!(format!(
            "연간 중위 매매가는 {}년 {}에서 {}년 {}{}",
            first.y,
            won_text(first.p as i64),
            last.y,
            won_text(last.p as i64),
            match c["dir"].as_str() {
                Some("up") => format!("으로 {pct} 올랐습니다."),
                Some("down") => format!("으로 {pct} 내렸습니다."),
                _ => "으로 비슷합니다.".to_string(),
            }
        ));
    }
    Some(view)
}

fn area_view(a: &AreaStat, main: Option<i32>) -> Value {
    let gap = match (a.sale6.or(a.med12), a.jmed6) {
        (Some(s), Some(j)) if s > j => Some(s - j),
        _ => None,
    };
    json!({
        "key": a.key,
        "main": main == Some(a.key),
        "label": format!("{}㎡", a.key),
        "range": if (a.hi - a.lo).abs() < 0.05 { fmt_num(a.lo, 2) } else { format!("{}~{}", fmt_num(a.lo, 2), fmt_num(a.hi, 2)) },
        "pyeong": pyeong(a.lo),
        "n12": a.n12,
        "n_prev": a.n_prev,
        "last": a.last.as_ref().map(deal),
        "med12": a.med12.map(|v| eok(v as i64)),
        "med12_won": a.med12.map(|v| won_text(v as i64)),
        "med3": a.med3.map(|v| eok(v as i64)),
        "yoy": match (a.med_prev, a.med12) { (Some(o), Some(n)) => change(o, n), _ => None },
        "high": a.high.as_ref().map(deal),
        "low": a.low.as_ref().map(deal),
        "jn6": a.jn6,
        "jmed6": a.jmed6.map(|v| eok(v as i64)),
        "jmed6_won": a.jmed6.map(|v| won_text(v as i64)),
        "jlast": a.jlast.as_ref().map(deal),
        "wn6": a.wn6,
        "wolse": match (a.wdep6, a.wrent6) { (Some(d), Some(r)) => Some(format!("{}/{}", eok(d as i64), fmt_num(r as f64, 0))), _ => None },
        "ratio": a.ratio.map(|r| fmt_num(r, 1)),
        "ratio_high": a.ratio.is_some_and(|r| r >= 80.0),
        "ratio_12m": a.ratio_12m,
        "gap": gap.map(|g| eok(g as i64)),
        "gap_won": gap.map(|g| won_text(g as i64)),
        "top": a.top.as_ref().map(|t| json!({
            "date": t.d.to_string(), "price": eok(t.p as i64), "won": won_text(t.p as i64), "floor": t.f, "direct": t.x,
            // The latest brokered deal against it; none when that is the record.
            "last": a.brokered.as_ref().map(deal),
            "change": a.brokered.as_ref().filter(|l| l.p < t.p).and_then(|l| change(t.p, l.p)),
            "is_last": a.brokered.as_ref().is_some_and(|l| l.p == t.p),
        })),
        "months": a.months.iter().rev().map(|m| json!({
            "month": m.m.format("%Y.%m").to_string(), "sn": m.sn, "sp": m.sp.map(|v| eok(v as i64)),
            "jn": m.jn, "jp": m.jp.map(|v| eok(v as i64)),
        })).collect::<Vec<_>>(),
    })
}

/// The plain-language summary under the headline, from the main area.
pub fn sentences(name: &str, s: &Summary) -> Vec<String> {
    let mut out = Vec::new();
    let Some(a) = s.areas.iter().find(|a| Some(a.key) == s.main) else { return out };
    let label = format!("전용 {}㎡({}평)", a.key, pyeong(a.lo));
    match (a.n12, a.med12) {
        (n, Some(m)) if n > 0 => {
            let mut text = format!("{name} {label}는 최근 1년 동안 {n}건 거래됐고 중위 매매가는 {}입니다", won_text(m as i64));
            if let Some(c) = a.med_prev.and_then(|o| change(o, m)) {
                let pct = c["pct"].as_str().unwrap_or("").trim_start_matches(['+', '-']).to_string();
                text.push_str(&match c["dir"].as_str() {
                    Some("up") => format!(". 그 전 1년보다 {pct} 올랐습니다."),
                    Some("down") => format!(". 그 전 1년보다 {pct} 내렸습니다."),
                    _ => ". 그 전 1년과 비슷합니다.".to_string(),
                });
            } else {
                text.push('.');
            }
            out.push(text);
        }
        _ => {
            if let Some(last) = &a.last {
                out.push(format!(
                    "{name} {label}는 최근 1년 매매가 없고, 마지막 거래는 {} {}입니다.",
                    last.d.format("%Y년 %-m월"),
                    won_text(last.p as i64)
                ));
            }
        }
    }
    if let (Some(from), Some(top), Some(last)) = (s.from, &a.top, &a.brokered) {
        let since = from.format("%Y년 %-m월");
        let drop = change(top.p, last.p).map(|c| c["pct"].as_str().unwrap_or("").trim_start_matches('-').to_string());
        out.push(match drop {
            Some(pct) if last.p < top.p => format!(
                "{since} 이후 최고가는 {} {}{}이고, 최근 중개거래({})는 그보다 {pct} 낮습니다.",
                top.d.format("%Y년 %-m월"),
                won_text(top.p as i64),
                top.f.map(|f| format!("({f}층)")).unwrap_or_default(),
                won_text(last.p as i64),
            ),
            _ => format!("최근 중개거래 {}은 {since} 이후 최고가입니다.", won_text(last.p as i64)),
        });
    }
    if let Some(j) = a.jmed6 {
        let mut text = format!("최근 6개월 전세 중위 보증금은 {}", won_text(j as i64));
        match (a.ratio, a.sale6.or(a.med12)) {
            (Some(r), Some(sale)) if sale > j => {
                text.push_str(&format!(
                    "으로 전세가율은 {}%, 매매가와 전세가의 차이는 {}입니다.",
                    fmt_num(r, 1),
                    won_text((sale - j) as i64)
                ));
            }
            (Some(r), _) => text.push_str(&format!("으로 전세가율은 {}%입니다.", fmt_num(r, 1))),
            _ => text.push_str("입니다."),
        }
        out.push(text);
    }
    out
}

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    let code = req.route.param("code").to_string();
    let id: i32 = req.route.param("complex").parse().map_err(|_| AppError::NotFound)?;
    #[allow(clippy::type_complexity)]
    let row: Option<(String, String, String, String, bool, Option<String>, Option<String>, Option<String>, Option<bool>)> = sqlx::query_as(
        "SELECT c.region_code, c.dong, c.jibun, c.apt_name, c.indexed, c.summary::text, r.sido, r.name, r.active
             FROM projects_aptcomplex c LEFT JOIN projects_region r ON r.code = c.region_code WHERE c.id = $1",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?;
    let (region_code, dong, jibun, apt_name, indexed, summary, sido, region_name, active) = row.ok_or(AppError::NotFound)?;
    if region_code != code {
        return Ok(crate::app::redirect(&url(&region_code, id), true));
    }
    // A retired 시군구 code: the same complex now lives under the new code.
    if !active.unwrap_or(false) {
        let moved: Option<(String, i32)> = sqlx::query_as(
            "SELECT region_code, id FROM projects_aptcomplex
             WHERE region_code = ANY($1) AND dong = $2 AND jibun = $3 AND apt_name = $4 AND summary IS NOT NULL
             ORDER BY trades_12m DESC LIMIT 1",
        )
        .bind(successors(&code).iter().map(|c| c.to_string()).collect::<Vec<_>>())
        .bind(&dong)
        .bind(&jibun)
        .bind(&apt_name)
        .fetch_optional(&app.db)
        .await?;
        if let Some((c, i)) = moved {
            return Ok(crate::app::redirect(&url(&c, i), true));
        }
    }
    let sido = sido.unwrap_or_default();
    let region_name = region_name.unwrap_or_default();
    let summary: Option<Summary> = summary.as_deref().and_then(|s| serde_json::from_str(s).ok());
    let today = today_kst();
    let start = month_start(today, SALE_MONTHS - 1);
    let short = short_sido(&sido);
    let region_label = format!("{short} {region_name}");
    let name = display_name(&apt_name);

    let synced: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_apttrade_month WHERE region_code = $1 HAVING max(fetched_at) IS NOT NULL")
            .bind(&code)
            .fetch_optional(&app.db)
            .await?;
    #[allow(clippy::type_complexity)]
    let siblings: Vec<(i32, String, Option<i16>, i32, i32, Option<i32>, Option<Decimal>)> = sqlx::query_as(
        "SELECT id, apt_name, build_year, trades_12m, rents_12m, median_pyeong, jeonse_ratio FROM projects_aptcomplex
         WHERE region_code = $1 AND dong = $2 AND id <> $3 AND summary IS NOT NULL
         ORDER BY trades_12m + rents_12m DESC, id LIMIT 12",
    )
    .bind(&code)
    .bind(&dong)
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    let per_pyeong = summary.as_ref().and_then(|s| s.per_pyeong);
    #[allow(clippy::type_complexity)]
    let similar: Vec<(i32, String, String, Option<i16>, i32, Option<i32>)> = match per_pyeong {
        Some(p) => {
            sqlx::query_as(
                "SELECT id, apt_name, dong, build_year, trades_12m, median_pyeong FROM projects_aptcomplex
             WHERE region_code = $1 AND dong <> $2 AND median_pyeong IS NOT NULL AND trades_12m >= 3
             ORDER BY abs(median_pyeong - $3), id LIMIT 8",
            )
            .bind(&code)
            .bind(&dong)
            .bind(p)
            .fetch_all(&app.db)
            .await?
        }
        None => Vec::new(),
    };

    let view = summary.as_ref().map(|s| {
        let main = s.areas.iter().find(|a| Some(a.key) == s.main);
        let mut charts: Vec<Value> = s.areas.iter().filter_map(|a| chart(a, &s.trades, start, today)).collect();
        // The main area's chart first and open.
        charts.sort_by_key(|c| c["key"].as_i64() != s.main.map(i64::from));
        let area_label = |key: i64| s.areas.iter().find(|a| i64::from(a.key) == key).map(|a| format!("{}㎡ ({}평)", a.key, pyeong(a.lo)));
        let charts: Vec<Value> = charts
            .into_iter()
            .map(|mut c| {
                c["label"] = json!(area_label(c["key"].as_i64().unwrap_or(0)));
                c
            })
            .collect();
        let mut histories: Vec<Value> = match s.from {
            Some(from) => s.areas.iter().filter_map(|a| history(a, from, today)).collect(),
            None => Vec::new(),
        };
        histories.sort_by_key(|h| h["key"].as_i64() != s.main.map(i64::from));
        for h in &mut histories {
            h["label"] = json!(area_label(h["key"].as_i64().unwrap_or(0)));
        }
        json!({
            "from": s.from.map(|d| d.format("%Y.%m").to_string()),
            "from_text": s.from.map(|d| d.format("%Y년 %-m월").to_string()),
            "jeonse_from_text": s.jeonse_from.map(|d| d.format("%Y년 %-m월").to_string()),
            "histories": histories,
            "build_year": s.build_year,
            "age": s.build_year.map(|y| today.year() - i32::from(y)),
            "n12": s.n12, "n3": s.n3, "r12": s.r12, "j12": s.j12, "w12": s.w12,
            "per_pyeong": s.per_pyeong.map(|v| fmt_num(v as f64, 0)),
            "vs_region": match (s.region_per_pyeong, s.per_pyeong) { (Some(r), Some(p)) => change(r, p), _ => None },
            "region_per_pyeong": s.region_per_pyeong.map(|v| fmt_num(v as f64, 0)),
            "rank": s.rank.map(|(r, n)| json!({"rank": r, "total": n})),
            "last_trade": s.last_trade.map(|d| d.to_string()),
            "main": main.map(|a| area_view(a, s.main)),
            "areas": s.areas.iter().map(|a| area_view(a, s.main)).collect::<Vec<_>>(),
            "charts": charts,
            "sentences": sentences(&name, s),
            "trades": s.trades.iter().take(30).map(|t| json!({
                "date": t.d.to_string(), "area": fmt_num(t.a, 2), "pyeong": pyeong(t.a), "floor": t.f,
                "price": eok(t.p as i64), "cancelled": t.c, "direct": t.x, "bulk": t.b,
            })).collect::<Vec<_>>(),
            "trades_total": s.trades.len(),
            "bulk": s.bulk,
            "rents": s.rents.iter().take(30).map(|r| json!({
                "date": r.d.to_string(), "area": fmt_num(r.a, 2), "pyeong": pyeong(r.a), "floor": r.f,
                "kind": if r.m == 0 { "전세" } else { "월세" },
                "price": crate::handlers::realestate::rent_text(r.dep, r.m),
                "renewal": r.rn, "rr_used": r.rr,
                "previous": r.pd.map(|d| crate::handlers::realestate::rent_text(d, r.pm.unwrap_or(0))),
            })).collect::<Vec<_>>(),
            "renewals": s.renewals,
            "rr_used": s.rr_used,
            "raise_n": s.raise_n,
            "raise_pct": s.raise_pct.map(|v| fmt_num(v, 1)),
        })
    });
    let has_data = view.is_some();
    let ratio_text = |r: &Option<Decimal>| r.as_ref().map(|v| fmt_num(num(v), 1));
    render(
        app,
        &req,
        "apt-complex.html",
        json!({
            "id": id,
            "code": code,
            "apt_name": apt_name,
            "name": name,
            "dong": dong,
            "jibun": jibun,
            "sido": sido,
            "short_sido": short,
            "region_name": region_name,
            "region_label": region_label,
            "region_url": crate::routes::reverse("apt_trade_region", std::slice::from_ref(&code)).unwrap_or_default(),
            "indexable": indexed && has_data && active.unwrap_or(false),
            "has_data": has_data,
            "s": view,
            "siblings": siblings.iter().map(|(i, n, y, t, r, p, ratio)| json!({
                "url": url(&code, *i), "name": n, "built": y, "trades": t, "rents": r,
                "per_pyeong": p.map(|v| fmt_num(v as f64, 0)), "ratio": ratio_text(ratio),
            })).collect::<Vec<_>>(),
            "similar": similar.iter().map(|(i, n, d, y, t, p)| json!({
                "url": url(&code, *i), "name": n, "dong": d, "built": y, "trades": t,
                "per_pyeong": p.map(|v| fmt_num(v as f64, 0)),
            })).collect::<Vec<_>>(),
            "synced_at": synced.map(|(t,)| t.with_timezone(&*KST).format("%Y-%m-%d %H:%M").to_string()),
            "has_key": !app.config.data_go_kr_api_key.is_empty(),
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::apt_complex::{MonthPt, TopDeal};

    #[test]
    fn names_and_changes() {
        assert_eq!(display_name("은마"), "은마 아파트");
        assert_eq!(display_name("목동신시가지7단지아파트"), "목동신시가지7단지아파트");
        assert_eq!(change(200000, 220000).unwrap()["pct"], "+10.0%");
        assert_eq!(change(200000, 180000).unwrap()["dir"], "down");
        assert_eq!(change(200000, 200000).unwrap()["pct"], "0.0%");
        assert!(change(0, 1).is_none());
        assert_eq!(axis_step(100000.0), 25000.0);
        assert_eq!(axis_step(7000.0), 2000.0);
    }

    #[test]
    fn builds_a_chart() {
        let d = |s: &str| s.parse::<NaiveDate>().unwrap();
        let area = AreaStat {
            key: 84,
            lo: 84.4,
            hi: 84.4,
            n12: 2,
            n_prev: 0,
            last: None,
            med12: None,
            med_prev: None,
            med3: None,
            high: None,
            low: None,
            sale6: None,
            jn6: 0,
            jmed6: None,
            jlast: None,
            wn6: 0,
            wdep6: None,
            wrent6: None,
            ratio: None,
            ratio_12m: false,
            ratio_prev: None,
            months: vec![
                MonthPt { m: d("2026-01-01"), sn: 1, sp: Some(200000), jn: 1, jp: Some(80000) },
                MonthPt { m: d("2026-11-01"), sn: 1, sp: Some(240000), jn: 0, jp: None },
            ],
            top: None,
            brokered: None,
            years: vec![],
            quarters: vec![],
            jeonse_quarters: vec![],
        };
        let trades = vec![
            TradePt { d: d("2026-01-10"), a: 84.43, f: None, p: 200000, c: false, x: false, b: false, s: None },
            TradePt { d: d("2026-11-10"), a: 84.97, f: None, p: 240000, c: false, x: false, b: false, s: None },
            TradePt { d: d("2026-11-11"), a: 84.97, f: None, p: 990000, c: true, x: false, b: false, s: None },
            TradePt { d: d("2026-11-12"), a: 59.9, f: None, p: 150000, c: false, x: false, b: false, s: None },
            TradePt { d: d("2026-11-13"), a: 84.0, f: None, p: 10000, c: false, x: false, b: true, s: None },
        ];
        let c = chart(&area, &trades, d("2025-01-01"), d("2026-12-17")).unwrap();
        assert_eq!(c["sales"], 2);
        assert_eq!(c["lo"], "5억");
        assert_eq!(c["hi"], "25억");
        assert_eq!(c["sale_line"].as_str().unwrap().split(' ').count(), 2);
        assert!(c["jeonse_line"].as_str().unwrap().is_empty());
        assert!(c["single_jeonse"].is_object());
        assert_eq!(c["start"], "2025.01");

        // Long-term prices: nothing before the job has them.
        let (from, today) = (d("2016-12-01"), d("2026-12-17"));
        assert!(history(&area, from, today).is_none());
        let year = |y, n, p| YearPt { y, n, p, h: p + 10000, l: p - 10000, j: None };
        let area = AreaStat {
            top: Some(TopDeal { d: d("2021-10-02"), p: 290000, f: Some(5), x: false }),
            years: vec![year(2016, 1, 110000), year(2017, 9, 120000), year(2018, 8, 150000), year(2021, 4, 280000), year(2026, 2, 240000)],
            quarters: vec![(2016 * 4 + 3, 110000), (2017 * 4, 120000), (2021 * 4 + 3, 280000), (2026 * 4 + 3, 240000)],
            ..area
        };
        let h = history(&area, from, today).unwrap();
        assert_eq!((&h["lo"], &h["hi"], &h["start"], &h["end"]), (&json!("10억"), &json!("30억"), &json!("2016.12"), &json!("2026.12")));
        assert_eq!(h["line"].as_str().unwrap().split(' ').count(), 4);
        assert_eq!(h["top"]["y"], "12.0");
        assert_eq!(h["text"], "연간 중위 매매가는 2017년 12억원에서 2026년 24억원으로 100.0% 올랐습니다.");
        let years = h["years"].as_array().unwrap();
        assert_eq!(years.iter().map(|y| y["year"].as_i64().unwrap()).collect::<Vec<_>>(), [2026, 2021, 2018, 2017, 2016]);
        assert_eq!((&years[0]["partial"], &years[4]["partial"], &years[1]["partial"]), (&json!("올해"), &json!("12월부터"), &Value::Null));
        // Compared with the year before only: not across a gap, and not with
        // a year that is stored in part.
        assert_eq!(years.iter().map(|y| y["yoy"]["pct"].as_str()).collect::<Vec<_>>(), [None, None, Some("+25.0%"), None, None]);
        assert_eq!((&h["has_jeonse"], &years[0]["jeonse"]), (&json!(false), &Value::Null));

        // With 전세: its own line on the same axis, and the 전세가율 by year.
        let mut area = area;
        area.jeonse_quarters = vec![(2018 * 4, 60000), (2026 * 4 + 3, 120000)];
        (area.years[2].j, area.years[4].j) = (Some(60000), Some(120000));
        // A 전세 median far off the 매매 one is two different kinds of deals.
        area.years[3].j = Some(20000);
        let h = history(&area, from, today).unwrap();
        assert_eq!((&h["has_jeonse"], &h["lo"]), (&json!(true), &json!("0")));
        assert_eq!(h["jeonse_line"].as_str().unwrap().split(' ').count(), 2);
        let years: Vec<_> = h["years"].as_array().unwrap().iter().map(|y| (y["jeonse"].as_str(), y["ratio"].as_str())).collect();
        assert_eq!(years, [(Some("12억"), Some("50%")), (Some("2억"), None), (Some("6억"), Some("40%")), (None, None), (None, None)]);
    }
}
