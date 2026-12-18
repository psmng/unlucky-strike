//! 로또 pages: the number generator (/projects/lotto-number-generator/) and
//! one 당첨번호 page (/projects/lotto-results/) with the latest or a chosen
//! round, every round's numbers, a ticket check and number statistics. Both
//! read `projects_lottodraw`, which `jobs::lotto` fills; with no rows yet the
//! 당첨번호 page says so and stays noindex. No page per round on purpose:
//! Jo chose one page over 1,000+ near-alike URLs (2026-12-18).

use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::handlers::{PageInfo, strict_page};
use crate::lotto::{self, Draw, Stats, comma, won_short};
use crate::routes::reverse;
use crate::util::KST;

/// Rounds in the "recent" columns and the generator's weighting.
pub const RECENT: usize = 100;
/// Rounds per page in the full list.
const PER_PAGE: i64 = 50;

pub struct Data {
    pub draws: Vec<Draw>,
    pub stats: Stats,
    pub fetched_at: Option<String>,
}

impl Data {
    fn latest(&self) -> Option<&Draw> {
        self.draws.last()
    }

    fn get(&self, round: i32) -> Option<&Draw> {
        // Rounds are contiguous from 1 once backfilled; search to be safe.
        self.draws.binary_search_by_key(&round, |d| d.round).ok().map(|i| &self.draws[i])
    }
}

/// All draws (about 1,300 small rows) and their statistics. Keyed by the
/// row count and the last fetch time, so a sync shows up on the next request
/// (a time-only cache kept serving the empty table for minutes after the
/// first backfill); the key query is one index-free aggregate over ~1,300 rows.
static DATA: crate::util::TtlCache<(i64, Option<DateTime<Utc>>), Data> = crate::util::TtlCache::new(std::time::Duration::from_secs(3600));

pub async fn load(db: &PgPool) -> anyhow::Result<Arc<Data>> {
    let key: (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT count(*), max(fetched_at) FROM projects_lottodraw").fetch_one(db).await?;
    DATA.get_or_load(key, || load_fresh(db)).await
}

type Row = (i32, NaiveDate, Vec<i16>, i16, Option<Vec<i64>>, Option<Vec<i64>>, Option<i64>);

async fn load_fresh(db: &PgPool) -> anyhow::Result<Data> {
    let rows: Vec<Row> =
        sqlx::query_as("SELECT round, draw_date, numbers, bonus, winners, prizes, total_sales FROM projects_lottodraw ORDER BY round")
            .fetch_all(db)
            .await?;
    let five = |v: Option<Vec<i64>>| v.and_then(|v| <[i64; 5]>::try_from(v).ok());
    let draws: Vec<Draw> = rows
        .into_iter()
        .filter_map(|(round, date, numbers, bonus, winners, prizes, total_sales)| {
            let numbers = <[i16; 6]>::try_from(numbers).ok()?;
            Some(Draw { round, date, numbers, bonus, winners: five(winners), prizes: five(prizes), total_sales })
        })
        .collect();
    let fetched: Option<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT max(fetched_at) FROM projects_lottodraw HAVING max(fetched_at) IS NOT NULL").fetch_optional(db).await?;
    let stats = lotto::stats(&draws, RECENT);
    Ok(Data { draws, stats, fetched_at: fetched.map(|(t,)| t.with_timezone(&*KST).format("%Y-%m-%d %H:%M").to_string()) })
}

/// A round shown in the panel of the one 로또 page.
pub fn round_url(round: i32) -> String {
    format!("{}?round={round}", reverse("lotto_results", &[]).unwrap())
}

fn ball(n: i16) -> Value {
    json!({"n": n, "band": lotto::band(n)})
}

fn now_kst() -> chrono::NaiveDateTime {
    Utc::now().with_timezone(&*KST).naive_local()
}

/// Everything a page shows about one draw.
fn draw_json(d: &Draw) -> Value {
    let ranks: Option<Vec<Value>> = d.winners.zip(d.prizes).map(|(w, p)| {
        lotto::RANKS
            .iter()
            .enumerate()
            .map(|(i, (name, rule))| {
                let tax = lotto::tax(p[i]);
                json!({
                    "name": name, "rule": rule, "winners": comma(w[i]), "winners_n": w[i],
                    "prize": comma(p[i]), "prize_n": p[i], "prize_short": won_short(p[i]),
                    "total": comma(w[i] * p[i]), "total_short": won_short(w[i] * p[i]),
                    "net": comma(p[i] - tax), "net_short": won_short(p[i] - tax), "taxed": tax > 0,
                })
            })
            .collect()
    });
    let bands = d.band_counts();
    json!({
        "round": d.round,
        "url": round_url(d.round),
        "date": d.date.to_string(),
        "date_text": lotto::date_text(d.date),
        "short_date": format!("{}.{:02}.{:02}", d.date.format("%Y"), d.date.format("%m"), d.date.format("%d")),
        "numbers": d.numbers.iter().map(|&n| ball(n)).collect::<Vec<_>>(),
        "numbers_text": d.numbers.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", "),
        "bonus": ball(d.bonus),
        "sum": d.sum(),
        "odd": d.odd(),
        "even": 6 - d.odd(),
        "high": d.high(),
        "low": 6 - d.high(),
        "consecutive": d.consecutive_pairs(),
        "bands": bands,
        "ranks": ranks,
        "rank1_winners": d.winners.map(|w| w[0]),
        "rank1_prize": d.prizes.map(|p| won_short(p[0])),
        "rank1_net": d.prizes.map(|p| won_short(p[0] - lotto::tax(p[0]))),
        "total_sales": d.total_sales.map(won_short),
    })
}

fn next_json(now: chrono::NaiveDateTime) -> Value {
    let (round, date) = lotto::next_draw(now);
    let days = (date - now.date()).num_days();
    json!({
        "round": round,
        "url": round_url(round),
        "date": date.to_string(),
        "date_text": lotto::date_text(date),
        "days": days,
        "when": match days { 0 => "오늘".to_string(), 1 => "내일".to_string(), d => format!("{d}일 뒤") },
        "sales_open": !(days == 0 && now.time() >= lotto::SALES_CLOSE),
    })
}

/// The `my` query value checked against one draw or all of them.
fn read_pick(req: &Req) -> (Option<String>, Option<Result<Vec<i16>, &'static str>>) {
    match req.get("my").map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => (Some(crate::util::truncate_chars(text, 60)), Some(lotto::parse_pick(text))),
        None => (None, None),
    }
}

fn pick_balls(pick: &[i16], d: Option<&Draw>) -> Vec<Value> {
    pick.iter()
        .map(|&n| {
            let hit = d.is_some_and(|d| d.numbers.contains(&n));
            let bonus = d.is_some_and(|d| d.bonus == n);
            json!({"n": n, "band": lotto::band(n), "hit": hit, "bonus_hit": bonus})
        })
        .collect()
}

fn common(data: &Data, now: chrono::NaiveDateTime) -> Value {
    json!({
        "has_data": !data.draws.is_empty(),
        "fetched_at": data.fetched_at,
        "next": next_json(now),
        "latest": data.latest().map(draw_json),
        "results_url": reverse("lotto_results", &[]).unwrap(),
        "generator_url": reverse("lotto_number_generator", &[]).unwrap(),
    })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

pub async fn generator(app: &Shared, req: Req) -> HandlerResult {
    let data = load(&app.db).await?;
    let now = now_kst();
    let s = &data.stats;
    // Small JSON for the generator's options: recent counts and the last draw.
    let gen_data = json!({
        "window": s.recent_window,
        "recent": s.numbers.iter().map(|n| n.recent).collect::<Vec<_>>(),
        "last": data.latest().map(|d| d.numbers.to_vec()).unwrap_or_default(),
        "lastRound": data.latest().map(|d| d.round),
        "historyUrl": reverse("lotto_results", &[]).unwrap(),
    });
    render(
        app,
        &req,
        "lotto-number-generator.html",
        merge(common(&data, now), json!({"gen_data": gen_data.to_string(), "window": s.recent_window})),
    )
    .await
}

/// The first `n` numbers by `order`, as balls with their counts.
fn top(stats: &Stats, order: impl Fn(&lotto::NumberStat, &lotto::NumberStat) -> std::cmp::Ordering, n: usize) -> Vec<Value> {
    let mut list: Vec<&lotto::NumberStat> = stats.numbers.iter().collect();
    list.sort_by(|a, b| order(a, b));
    list.into_iter()
        .take(n)
        .map(|s| json!({"n": s.n, "band": s.band, "count": s.count, "recent": s.recent, "gap": s.gap, "last_round": s.last_round}))
        .collect()
}

fn history_json(data: &Data, pick: &[i16]) -> Value {
    let h = lotto::history(&data.draws, pick, 30);
    json!({
        "balls": pick_balls(pick, None),
        "text": pick.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", "),
        "wins": h.wins,
        "any": h.wins.iter().sum::<usize>(),
        "rounds": h.rounds.iter().map(|(r, rank)| {
            let d = data.get(*r);
            json!({"round": r, "rank": rank, "url": round_url(*r),
                   "date": d.map(|d| d.date.to_string()),
                   "prize": d.and_then(|d| d.prizes).map(|p| won_short(p[rank - 1])),
                   "balls": pick_balls(pick, d)})
        }).collect::<Vec<_>>(),
        "matches": h.matches,
        "total_prize": won_short(h.total_prize),
        "spent": won_short(data.draws.len() as i64 * 1000),
        "draws": data.draws.len(),
    })
}

/// The selected draw with what the panel shows around it.
fn selected_json(data: &Data, d: &Draw) -> Value {
    let prev = data.get(d.round - 1);
    // Numbers this draw shares with the one before (이월수), and how often
    // each number had come up by this round.
    let carried: Vec<i16> = prev.map(|p| d.numbers.iter().copied().filter(|n| p.numbers.contains(n)).collect()).unwrap_or_default();
    let upto: Vec<&Draw> = data.draws.iter().take_while(|x| x.round <= d.round).collect();
    let counts: Vec<Value> = d
        .numbers
        .iter()
        .map(|&n| {
            let times = upto.iter().filter(|x| x.numbers.contains(&n)).count();
            let before = upto.iter().rev().skip(1).find(|x| x.numbers.contains(&n)).map(|x| x.round);
            json!({"n": n, "band": lotto::band(n), "times": times, "gap": before.map(|b| d.round - b), "before": before})
        })
        .collect();
    merge(
        draw_json(d),
        json!({
            "prev": prev.map(|p| p.round),
            "next_round": data.get(d.round + 1).map(|n| n.round),
            "is_latest": data.latest().is_some_and(|l| l.round == d.round),
            "carried": carried,
            "counts": counts,
        }),
    )
}

/// Number statistics for the 통계 part of the page.
fn stats_json(data: &Data) -> Value {
    let s = &data.stats;
    let n = s.rounds.max(1) as f64;
    let max_count = s.numbers.iter().map(|x| x.count).max().unwrap_or(1).max(1) as f64;
    let numbers: Vec<Value> = s
        .numbers
        .iter()
        .map(|x| {
            json!({
                "n": x.n, "band": x.band, "count": x.count, "bonus": x.bonus, "recent": x.recent,
                "pct": format!("{:.2}", x.count as f64 / n * 100.0),
                "bar": format!("{:.1}", x.count as f64 / max_count * 100.0),
                "last_round": x.last_round, "gap": x.gap,
            })
        })
        .collect();
    let pct = |c: usize| format!("{:.1}", c as f64 / n * 100.0);
    let dist = |arr: &[usize; 7]| -> Vec<Value> {
        arr.iter().enumerate().map(|(k, c)| json!({"k": k, "rest": 6 - k, "count": c, "pct": pct(*c)})).collect()
    };
    let sums: Vec<Value> = s.sums.iter().map(|(label, c)| json!({"label": label, "count": c, "pct": pct(*c)})).collect();
    let expected = [10.0, 10.0, 10.0, 10.0, 5.0].map(|w: f64| w * 6.0 / 45.0);
    let bands: Vec<Value> = lotto::BANDS
        .iter()
        .enumerate()
        .map(|(i, (lo, hi))| {
            json!({"band": i + 1, "label": format!("{lo}~{hi}"), "avg": format!("{:.2}", s.band_average[i]),
                   "expected": format!("{:.2}", expected[i])})
        })
        .collect();
    // 1등 records among draws with announced prizes.
    let announced: Vec<&Draw> = data.draws.iter().filter(|d| d.winners.is_some()).collect();
    let with_winner: Vec<&&Draw> = announced.iter().filter(|d| d.winners.unwrap()[0] > 0).collect();
    let rec = |d: Option<&&Draw>| {
        d.map(|d| json!({"round": d.round, "date": d.date.to_string(), "winners": d.winners.unwrap()[0], "prize": won_short(d.prizes.unwrap()[0])}))
    };
    let records = json!({
        "max_prize": rec(with_winner.iter().max_by_key(|d| d.prizes.unwrap()[0]).copied()),
        "min_prize": rec(with_winner.iter().min_by_key(|d| d.prizes.unwrap()[0]).copied()),
        "most_winners": rec(with_winner.iter().max_by_key(|d| d.winners.unwrap()[0]).copied()),
        "no_winner": announced.len() - with_winner.len(),
        "announced": announced.len(),
        "avg_prize": (!with_winner.is_empty()).then(|| won_short(with_winner.iter().map(|d| d.prizes.unwrap()[0]).sum::<i64>() / with_winner.len() as i64)),
        "avg_winners": (!announced.is_empty()).then(|| format!("{:.1}", announced.iter().map(|d| d.winners.unwrap()[0]).sum::<i64>() as f64 / announced.len() as f64)),
    });
    let by = |order: fn(&lotto::NumberStat, &lotto::NumberStat) -> std::cmp::Ordering| top(s, order, 6);
    json!({
        "rounds": s.rounds, "first_round": s.first_round, "last_round": s.last_round, "window": s.recent_window,
        "average_sum": format!("{:.1}", s.average_sum), "expected_count": format!("{:.1}", s.rounds as f64 * 6.0 / 45.0),
        "consecutive_pct": pct(s.with_consecutive),
        "numbers": numbers,
        "hot_all": by(|a, b| b.count.cmp(&a.count).then(a.n.cmp(&b.n))),
        "cold_all": by(|a, b| a.count.cmp(&b.count).then(a.n.cmp(&b.n))),
        "hot_recent": by(|a, b| b.recent.cmp(&a.recent).then(a.n.cmp(&b.n))),
        "long_gap": by(|a, b| b.gap.cmp(&a.gap).then(a.n.cmp(&b.n))),
        "odd": dist(&s.odd), "high": dist(&s.high), "repeats": dist(&s.repeats), "sums": sums, "bands": bands,
        "records": records,
    })
}

/// /projects/lotto-results/: one page for everything. `?round=N` shows that
/// round in the top panel, `?my=...` checks a ticket against it and against
/// every draw; both are noindex with the canonical on the plain page.
pub async fn results(app: &Shared, req: Req) -> HandlerResult {
    let data = load(&app.db).await?;
    let now = now_kst();
    let newest = data.latest().map(|d| d.round).unwrap_or(0);
    let (next_round, _) = lotto::next_draw(now);
    let asked = req.get("round").map(|r| r.trim().trim_end_matches('회').trim()).filter(|r| !r.is_empty());
    let mut round_error: Option<String> = None;
    let mut pending: Option<Value> = None;
    let mut selected = data.latest();
    if let Some(raw) = asked {
        match raw.parse::<i32>() {
            Ok(r) if data.get(r).is_some() => selected = data.get(r),
            // The coming draw (or one drawn but not collected yet).
            Ok(r) if r > newest && r <= next_round => {
                let date = lotto::draw_date(r);
                pending = Some(json!({"round": r, "drawn": r < next_round, "date_text": lotto::date_text(date)}));
            }
            _ => round_error = Some(format!("1회부터 {}회 사이 회차를 입력하세요.", newest.max(1))),
        }
    }
    let count = data.draws.len() as i64;
    let page: PageInfo = strict_page(req.get("page"), count, PER_PAGE)?;
    let start = page.offset(PER_PAGE) as usize;
    let rows: Vec<Value> = data.draws.iter().rev().skip(start).take(PER_PAGE as usize).map(draw_json).collect();
    // Every page by its round range, so each round is two clicks from here.
    let pages: Vec<Value> = (1..=page.num_pages)
        .filter(|_| count > 0)
        .map(|p| {
            let hi = data.draws.len() as i64 - (p - 1) * PER_PAGE;
            let lo = (hi - PER_PAGE + 1).max(1);
            let at = |i: i64| data.draws[(i - 1) as usize].round;
            json!({"n": p, "label": format!("{}~{}", at(lo), at(hi)), "current": p == page.number})
        })
        .collect();
    let (my_text, pick) = read_pick(&req);
    let (check, history, my_error) = match pick {
        Some(Ok(p)) if !data.draws.is_empty() => {
            let check = selected.filter(|_| pending.is_none()).map(|d| {
                let rank = d.rank_of(&p);
                json!({"round": d.round, "balls": pick_balls(&p, Some(d)), "matches": d.matches(&p), "rank": rank,
                       "prize": rank.and_then(|r| d.prizes.map(|pz| won_short(pz[r - 1])))})
            });
            (check, Some(history_json(&data, &p)), None)
        }
        Some(Err(e)) => (None, None, Some(e)),
        _ => (None, None, None),
    };
    render(
        app,
        &req,
        "lotto-results.html",
        merge(
            common(&data, now),
            json!({
                "draw": if pending.is_some() { None } else { selected.map(|d| selected_json(&data, d)) },
                "pending": pending, "round_error": round_error, "asked_round": asked.map(str::to_string),
                "rows": rows, "page": page, "pages": pages,
                "my_text": my_text, "my_error": my_error, "check": check, "history": history,
                "first_round": data.draws.first().map(|d| d.round),
                "stats": (!data.draws.is_empty()).then(|| stats_json(&data)),
            }),
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(round_url(1254), "/projects/lotto-results/?round=1254");
    }
}
