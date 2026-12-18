//! 로또 6/45 당첨번호 job: winning numbers, bonus, 1~5등 winners and prizes
//! and total sales per round from 동행복권 (the official operator) into
//! `projects_lottodraw`.
//!
//! 동행복권 has no published API. Since its 2025 site renewal the result page
//! loads `/lt645/selectPstLt645Info.do` (JSON `{"data": {"list": [...]}}`
//! with `ltEpsd`, `ltRflYmd`, `tm1WnNo`..`tm6WnNo`, `bnsWnNo`,
//! `rnk1WnNope`.., `rnk1WnAmt`.., `wholEpsdSumNtslAmt`); the old
//! `common.do?method=getLottoNumber` field names are read too in case it
//! comes back. The first run backfills every round in ranges of 100; later
//! runs ask only for new rounds plus the newest stored one (prizes can be
//! announced after the numbers). A round still missing a day and a half
//! after its draw fails the job, so it shows on /admin/system/jobs/.

use std::time::Duration;

use chrono::{NaiveDate, Utc};
use serde_json::Value;
use sqlx::PgPool;

use super::{RETRY, send_with_retry};
use crate::lotto::{self, Draw};
use crate::util::KST;

const URL: &str = "https://www.dhlottery.co.kr/lt645/selectPstLt645Info.do";
const REFERER: &str = "https://www.dhlottery.co.kr/lt645/result";
const SOURCE: &str = "동행복권";
/// Rounds asked for in one request.
const CHUNK: i32 = 100;
/// Single-round requests per run when ranges do not work.
const MAX_SINGLE: usize = 300;
/// Pause between requests, to be gentle with the operator's site.
const PAUSE: Duration = Duration::from_millis(400);
/// A draw not published this long after it took place fails the job.
const OVERDUE_HOURS: i64 = 36;

fn int(v: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|k| match v.get(*k)? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().replace(',', "").parse::<i64>().ok(),
        _ => None,
    })
}

fn date(v: &Value) -> Option<NaiveDate> {
    let text = match v.get("ltRflYmd").or_else(|| v.get("drwNoDate"))? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    NaiveDate::parse_from_str(digits.get(..8)?, "%Y%m%d").ok()
}

/// The rows of an answer, wherever the list sits.
fn rows(payload: &Value) -> Vec<&Value> {
    let candidates = [
        payload.pointer("/data/list"),
        payload.get("list"),
        payload.get("data").filter(|d| d.is_array()),
        Some(payload).filter(|p| p.is_array()),
    ];
    if let Some(list) = candidates.into_iter().flatten().find_map(|v| v.as_array()) {
        return list.iter().collect();
    }
    // A single round as a bare object (old API).
    if int(payload, &["ltEpsd", "drwNo"]).is_some() { vec![payload] } else { Vec::new() }
}

/// One draw from an answer row, or why it was skipped.
pub fn parse_row(v: &Value) -> Result<Draw, String> {
    let round = int(v, &["ltEpsd", "drwNo"]).filter(|r| *r > 0).ok_or("no round")? as i32;
    let mut numbers = [0i16; 6];
    for (i, slot) in numbers.iter_mut().enumerate() {
        let n = int(v, &[&format!("tm{}WnNo", i + 1), &format!("drwtNo{}", i + 1)]).ok_or(format!("round {round}: no number"))?;
        *slot = n as i16;
    }
    let bonus = int(v, &["bnsWnNo", "bnusNo"]).ok_or(format!("round {round}: no bonus"))? as i16;
    numbers.sort_unstable();
    let valid = numbers.iter().chain([&bonus]).all(|n| (1..=45).contains(n))
        && numbers.windows(2).all(|w| w[0] < w[1])
        && !numbers.contains(&bonus);
    if !valid {
        return Err(format!("round {round}: invalid numbers"));
    }
    let date = date(v).unwrap_or_else(|| lotto::draw_date(round));
    let pairs: Vec<(Option<i64>, Option<i64>)> =
        (1..=5).map(|k| (int(v, &[&format!("rnk{k}WnNope")]), int(v, &[&format!("rnk{k}WnAmt")]))).collect();
    // Before the prizes are announced the counts are missing or zero; 5등
    // always has winners once they are.
    let announced = pairs.iter().all(|(w, p)| w.is_some() && p.is_some()) && pairs[4].0.unwrap_or(0) > 0;
    let (winners, prizes) = if announced {
        let mut w = [0i64; 5];
        let mut p = [0i64; 5];
        for (i, (a, b)) in pairs.iter().enumerate() {
            w[i] = a.unwrap_or(0).max(0);
            p[i] = b.unwrap_or(0).max(0);
        }
        (Some(w), Some(p))
    } else {
        (None, None)
    };
    let total_sales = int(v, &["wholEpsdSumNtslAmt", "totSellamnt"]).filter(|s| *s > 0);
    Ok(Draw { round, date, numbers, bonus, winners, prizes, total_sales })
}

/// Draws in an answer; rows that do not parse are logged and skipped.
pub fn parse(payload: &Value) -> Vec<Draw> {
    rows(payload)
        .into_iter()
        .filter_map(|r| match parse_row(r) {
            Ok(d) => Some(d),
            Err(e) => {
                tracing::warn!("{SOURCE}: skipped a row ({e})");
                None
            }
        })
        .collect()
}

async fn fetch(http: &reqwest::Client, params: &[(&str, String)]) -> anyhow::Result<Vec<Draw>> {
    let response = send_with_retry(
        || {
            http.get(URL)
                .query(params)
                .header("X-Requested-With", "XMLHttpRequest")
                .header(reqwest::header::ACCEPT, "application/json, text/javascript, */*; q=0.01")
                .header(reqwest::header::REFERER, REFERER)
                .header(reqwest::header::USER_AGENT, "Mozilla/5.0 (compatible; unluckystrike/1.0; +https://unluckystrike.com)")
        },
        SOURCE,
        RETRY,
    )
    .await
    .map_err(anyhow::Error::msg)?;
    let text = response.text().await.map_err(|e| anyhow::anyhow!("{SOURCE} answer unreadable: {}", super::describe_error(e)))?;
    // A queue or block page comes back as HTML with status 200.
    let payload: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| anyhow::anyhow!("{SOURCE} returned a non-JSON page (blocked or busy?)"))?;
    Ok(parse(&payload))
}

pub async fn save(db: &PgPool, draws: &[Draw]) -> anyhow::Result<usize> {
    let mut changed = 0;
    let mut tx = db.begin().await?;
    for d in draws {
        let (was_changed,): (bool,) = sqlx::query_as(
            "INSERT INTO projects_lottodraw (round, draw_date, numbers, bonus, winners, prizes, total_sales)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (round) DO UPDATE SET
               draw_date = EXCLUDED.draw_date, numbers = EXCLUDED.numbers, bonus = EXCLUDED.bonus,
               winners = COALESCE(EXCLUDED.winners, projects_lottodraw.winners),
               prizes = COALESCE(EXCLUDED.prizes, projects_lottodraw.prizes),
               total_sales = COALESCE(EXCLUDED.total_sales, projects_lottodraw.total_sales),
               fetched_at = now(),
               changed_at = CASE WHEN (projects_lottodraw.draw_date, projects_lottodraw.numbers, projects_lottodraw.bonus,
                                       projects_lottodraw.winners, projects_lottodraw.prizes, projects_lottodraw.total_sales)
                                      IS DISTINCT FROM
                                      (EXCLUDED.draw_date, EXCLUDED.numbers, EXCLUDED.bonus,
                                       COALESCE(EXCLUDED.winners, projects_lottodraw.winners),
                                       COALESCE(EXCLUDED.prizes, projects_lottodraw.prizes),
                                       COALESCE(EXCLUDED.total_sales, projects_lottodraw.total_sales))
                            THEN now() ELSE projects_lottodraw.changed_at END
             RETURNING changed_at = now()",
        )
        .bind(d.round)
        .bind(d.date)
        .bind(d.numbers.to_vec())
        .bind(d.bonus)
        .bind(d.winners.map(|w| w.to_vec()))
        .bind(d.prizes.map(|p| p.to_vec()))
        .bind(d.total_sales)
        .fetch_one(&mut *tx)
        .await?;
        if was_changed {
            changed += 1;
        }
    }
    tx.commit().await?;
    Ok(changed)
}

/// Rounds to ask for: every missing round up to `latest` and recent rounds
/// whose prizes are still missing. Empty on most days (draws are weekly), so
/// the job then makes no request at all.
pub fn wanted(stored: &[(i32, bool)], latest: i32) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::new();
    let mut have = vec![false; latest.max(0) as usize + 1];
    for (round, announced) in stored {
        if (1..=latest).contains(round) {
            have[*round as usize] = true;
            // Old rounds without prize data stay as they are; only recent ones are re-read.
            if !announced && *round > latest - 4 {
                out.push(*round);
            }
        }
    }
    out.extend((1..=latest).filter(|r| !have[*r as usize]));
    out.sort_unstable();
    out.dedup();
    out
}

/// Consecutive runs of `rounds` (sorted), at most `CHUNK` long: (from, to).
pub fn ranges(rounds: &[i32]) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for &r in rounds {
        match out.last_mut() {
            Some((from, to)) if *to + 1 == r && r - *from < CHUNK => *to = r,
            _ => out.push((r, r)),
        }
    }
    out
}

pub async fn sync(db: &PgPool, http: &reqwest::Client) -> anyhow::Result<()> {
    let now = Utc::now().with_timezone(&*KST).naive_local();
    let latest = lotto::latest_drawn(now);
    let stored: Vec<(i32, bool)> = sqlx::query_as("SELECT round, winners IS NOT NULL FROM projects_lottodraw").fetch_all(db).await?;
    let want = wanted(&stored, latest);
    if want.is_empty() {
        println!("Lotto: up to date through round {latest}; nothing to fetch (next draw is on Saturday).");
        return Ok(());
    }
    let mut got: Vec<i32> = Vec::new();
    let mut changed = 0;
    for (i, (from, to)) in ranges(&want).into_iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(PAUSE).await;
        }
        let draws = fetch(http, &[("srchStrLtEpsd", from.to_string()), ("srchEndLtEpsd", to.to_string())]).await?;
        let draws: Vec<Draw> = draws.into_iter().filter(|d| d.round <= latest).collect();
        got.extend(draws.iter().map(|d| d.round));
        changed += save(db, &draws).await?;
    }
    // If ranges were ignored, ask for the rest one round at a time.
    let missing: Vec<i32> = want.iter().copied().filter(|r| !got.contains(r) && !stored.iter().any(|(s, _)| s == r)).collect();
    for &round in missing.iter().take(MAX_SINGLE) {
        tokio::time::sleep(PAUSE).await;
        let draws: Vec<Draw> = fetch(http, &[("srchLtEpsd", round.to_string())]).await?.into_iter().filter(|d| d.round <= latest).collect();
        got.extend(draws.iter().map(|d| d.round));
        changed += save(db, &draws).await?;
    }
    let still: Vec<i32> = missing.into_iter().filter(|r| !got.contains(r)).collect();
    println!("Lotto: asked for {} round(s), saved {changed} new or changed; latest drawn round {latest}.", want.len());
    let overdue: Vec<i32> =
        still.iter().copied().filter(|r| (now - lotto::draw_date(*r).and_time(lotto::DRAW_TIME)).num_hours() >= OVERDUE_HOURS).collect();
    if !overdue.is_empty() {
        anyhow::bail!(
            "{SOURCE}: {} round(s) still missing (e.g. {}); the answer format may have changed.",
            overdue.len(),
            overdue[overdue.len() - 1]
        );
    }
    if !still.is_empty() {
        println!("Lotto: round {} not published yet.", still[still.len() - 1]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_new_answer() {
        let payload: Value = serde_json::from_str(
            r#"{"resultCode":null,"data":{"list":[{"ltEpsd":1254,"ltRflYmd":"20261212","tm1WnNo":33,"tm2WnNo":3,"tm3WnNo":10,
              "tm4WnNo":14,"tm5WnNo":25,"tm6WnNo":44,"bnsWnNo":7,"rnk1WnNope":12,"rnk1WnAmt":2345678901,"rnk2WnNope":"80",
              "rnk2WnAmt":"55000000","rnk3WnNope":3000,"rnk3WnAmt":1500000,"rnk4WnNope":150000,"rnk4WnAmt":50000,
              "rnk5WnNope":2500000,"rnk5WnAmt":5000,"wholEpsdSumNtslAmt":"123,456,789,000"},
              {"ltEpsd":1255,"ltRflYmd":"20261219","tm1WnNo":1,"tm2WnNo":2,"tm3WnNo":3,"tm4WnNo":4,"tm5WnNo":5,"tm6WnNo":6,
              "bnsWnNo":7,"rnk1WnNope":0,"rnk1WnAmt":0,"rnk2WnNope":0,"rnk2WnAmt":0,"rnk3WnNope":0,"rnk3WnAmt":0,
              "rnk4WnNope":0,"rnk4WnAmt":0,"rnk5WnNope":0,"rnk5WnAmt":0},
              {"ltEpsd":1256,"tm1WnNo":1,"tm2WnNo":1,"tm3WnNo":3,"tm4WnNo":4,"tm5WnNo":5,"tm6WnNo":6,"bnsWnNo":7}]}}"#,
        )
        .unwrap();
        let draws = parse(&payload);
        assert_eq!(draws.len(), 2, "duplicate numbers are skipped");
        let d = &draws[0];
        assert_eq!((d.round, d.date, d.numbers, d.bonus), (1254, lotto::draw_date(1254), [3, 10, 14, 25, 33, 44], 7));
        assert_eq!(d.winners, Some([12, 80, 3000, 150000, 2500000]));
        assert_eq!(d.prizes.unwrap()[0], 2345678901);
        assert_eq!(d.total_sales, Some(123456789000));
        assert_eq!((draws[1].winners, draws[1].prizes), (None, None), "prizes not announced yet");
    }

    #[test]
    fn parses_old_answer() {
        let payload: Value = serde_json::from_str(
            r#"{"returnValue":"success","drwNo":1100,"drwNoDate":"2023-12-30","drwtNo1":17,"drwtNo2":26,"drwtNo3":21,
              "drwtNo4":31,"drwtNo5":27,"drwtNo6":43,"bnusNo":24,"totSellamnt":118000000000,"firstWinamnt":2500000000}"#,
        )
        .unwrap();
        let draws = parse(&payload);
        assert_eq!(draws.len(), 1);
        assert_eq!((draws[0].round, draws[0].numbers, draws[0].winners), (1100, [17, 21, 26, 27, 31, 43], None));
        assert!(parse(&serde_json::json!({"data": {"list": []}})).is_empty());
        assert!(parse(&serde_json::json!({"returnValue": "fail"})).is_empty());
    }

    #[test]
    fn picks_rounds_and_ranges() {
        assert_eq!(wanted(&[], 3), vec![1, 2, 3]);
        assert_eq!(wanted(&[(1, true), (2, true), (3, true)], 4), vec![4]);
        assert_eq!(wanted(&[(1, true), (2, true), (3, true)], 3), Vec::<i32>::new(), "nothing new: no request");
        assert_eq!(wanted(&[(1, true), (2, false), (3, true)], 3), vec![2]);
        assert_eq!(
            wanted(&[(1, false), (2, true), (3, true), (4, true), (5, true), (6, true)], 6),
            Vec::<i32>::new(),
            "old round not re-read"
        );
        assert_eq!(wanted(&[(1, true), (3, true)], 3), vec![2]);
        let all: Vec<i32> = (1..=250).collect();
        assert_eq!(ranges(&all), vec![(1, 100), (101, 200), (201, 250)]);
        assert_eq!(ranges(&[3, 4, 9]), vec![(3, 4), (9, 9)]);
    }
}
