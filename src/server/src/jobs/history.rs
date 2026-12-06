//! Long-run history job for the 경제 출생증명서 pages: monthly won/dollar
//! rate, consumer prices, KOSPI, base rate, deposit rate (Bank of Korea ECOS)
//! and WTI (FRED, EIA public domain) back to the 1960s, stored as `lh_<key>`
//! observations, plus daily KOSPI closes since 1995 for 징크스 연구소.
//! Monthly series sit on the first day of the month, annual ones on January
//! 1. The first run backfills everything; later runs refresh the last two
//! years (ECOS revises recent CPI and rate figures).

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::get_json;
use super::macro_data::{parse_ecos, parse_fred};

const ECOS_API_URL: &str = "https://ecos.bok.or.kr/api/StatisticSearch";
const FRED_API_URL: &str = "https://api.stlouisfed.org/fred/series/observations";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cycle {
    Daily,
    Monthly,
    Annual,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// ECOS stat code and item path (item codes joined by '/').
    Ecos(&'static str, &'static str),
    /// FRED series id (monthly).
    Fred(&'static str),
}

pub struct HistorySeries {
    pub key: &'static str,
    pub name: &'static str,
    pub source: Source,
    pub cycle: Cycle,
    /// First period the source has.
    pub first: NaiveDate,
}

const fn d(y: i32, m: u32) -> NaiveDate {
    match NaiveDate::from_ymd_opt(y, m, 1) {
        Some(date) => date,
        None => panic!("bad date"),
    }
}

/// ECOS 731Y004 (원/달러 월평균), 901Y009 (소비자물가지수 총지수, 2020=100),
/// 901Y014 (KOSPI 종가: 연 1976~, 월 2000.02~), 722Y001 (기준금리, 1999.05~),
/// 121Y002 (정기예금 신규취급 금리, 1996.01~); FRED MCOILWTICO (WTI 월평균).
pub static HISTORY_SERIES: &[HistorySeries] = &[
    HistorySeries {
        key: "usd",
        name: "원/달러 환율(월평균)",
        source: Source::Ecos("731Y004", "0000001/0000100"),
        cycle: Cycle::Monthly,
        first: d(1964, 5),
    },
    HistorySeries {
        key: "cpi", name: "소비자물가지수", source: Source::Ecos("901Y009", "0"), cycle: Cycle::Monthly, first: d(1965, 1)
    },
    HistorySeries {
        key: "kospi_y",
        name: "KOSPI 연말 종가",
        source: Source::Ecos("901Y014", "1070000"),
        cycle: Cycle::Annual,
        first: d(1976, 1),
    },
    HistorySeries {
        key: "kospi",
        name: "KOSPI 월말 종가",
        source: Source::Ecos("901Y014", "1070000"),
        cycle: Cycle::Monthly,
        first: d(2000, 2),
    },
    HistorySeries {
        key: "base",
        name: "한국은행 기준금리",
        source: Source::Ecos("722Y001", "0101000"),
        cycle: Cycle::Monthly,
        first: d(1999, 5),
    },
    HistorySeries {
        key: "deposit",
        name: "정기예금 금리(신규취급)",
        source: Source::Ecos("121Y002", "BEABAA211"),
        cycle: Cycle::Monthly,
        first: d(1996, 1),
    },
    HistorySeries {
        key: "kospi_d",
        name: "KOSPI 일별 종가",
        source: Source::Ecos("802Y001", "0001000"),
        cycle: Cycle::Daily,
        first: d(1995, 1),
    },
    HistorySeries {
        key: "wti", name: "WTI 원유(월평균)", source: Source::Fred("MCOILWTICO"), cycle: Cycle::Monthly, first: d(1986, 1)
    },
];

impl HistorySeries {
    pub fn metric(&self) -> String {
        format!("lh_{}", self.key)
    }
}

/// First period to request: everything when empty, else the last two years.
pub fn fetch_start(latest: Option<NaiveDate>, first: NaiveDate) -> NaiveDate {
    match latest {
        Some(l) => NaiveDate::from_ymd_opt(l.year() - 2, 1, 1).unwrap().max(first),
        None => first,
    }
}

fn period(date: NaiveDate, cycle: Cycle) -> String {
    match cycle {
        Cycle::Daily => date.format("%Y%m%d").to_string(),
        Cycle::Monthly => date.format("%Y%m").to_string(),
        Cycle::Annual => date.format("%Y").to_string(),
    }
}

/// ECOS TIME "202611" / "2026" to "20261101" / "20260101" so parse_ecos reads it.
pub fn normalize_periods(payload: &mut serde_json::Map<String, Value>) {
    if let Some(rows) = payload.get_mut("StatisticSearch").and_then(|s| s.get_mut("row")).and_then(|r| r.as_array_mut()) {
        for row in rows {
            let time = row.get("TIME").and_then(|t| t.as_str()).map(str::to_string);
            let fixed = match time.as_deref() {
                Some(t) if t.len() == 6 => Some(format!("{t}01")),
                Some(t) if t.len() == 4 => Some(format!("{t}0101")),
                _ => None,
            };
            if let Some(f) = fixed {
                row["TIME"] = Value::String(f);
            }
        }
    }
}

/// Request windows: daily series in four-year pieces (about 1,000 rows each).
pub fn windows(start: NaiveDate, end: NaiveDate, cycle: Cycle) -> Vec<(NaiveDate, NaiveDate)> {
    if cycle != Cycle::Daily {
        return vec![(start, end)];
    }
    let mut out = Vec::new();
    let mut from = start;
    while from <= end {
        let to = (from + chrono::Duration::days(4 * 365)).min(end);
        out.push((from, to));
        from = to + chrono::Duration::days(1);
    }
    out
}

async fn fetch(
    http: &reqwest::Client,
    ecos_key: &str,
    fred_key: &str,
    series: &HistorySeries,
    start: NaiveDate,
    today: NaiveDate,
) -> anyhow::Result<Vec<super::macro_data::Point>> {
    Ok(match series.source {
        Source::Ecos(stat, item) => {
            if ecos_key.is_empty() {
                anyhow::bail!("ECOS_API_KEY is not configured");
            }
            let cycle = match series.cycle {
                Cycle::Daily => "D",
                Cycle::Monthly => "M",
                Cycle::Annual => "A",
            };
            let url = format!(
                "{ECOS_API_URL}/{ecos_key}/json/kr/1/2000/{stat}/{cycle}/{}/{}/{item}",
                period(start, series.cycle),
                period(today, series.cycle)
            );
            let mut payload = get_json(http, &url, &[], "ECOS").await.map_err(anyhow::Error::msg)?;
            normalize_periods(&mut payload);
            parse_ecos(&payload).map_err(anyhow::Error::msg)?
        }
        Source::Fred(id) => {
            if fred_key.is_empty() {
                anyhow::bail!("FRED_API_KEY is not configured");
            }
            let params = [
                ("series_id", id.to_string()),
                ("api_key", fred_key.to_string()),
                ("file_type", "json".to_string()),
                ("observation_start", start.to_string()),
                ("observation_end", today.to_string()),
                ("sort_order", "asc".to_string()),
                ("limit", "2000".to_string()),
            ];
            parse_fred(&get_json(http, FRED_API_URL, &params, "FRED").await.map_err(anyhow::Error::msg)?).map_err(anyhow::Error::msg)?
        }
    })
}

async fn sync_series(
    db: &PgPool,
    http: &reqwest::Client,
    ecos_key: &str,
    fred_key: &str,
    series: &HistorySeries,
    today: NaiveDate,
) -> anyhow::Result<usize> {
    let latest: Option<(NaiveDate,)> =
        sqlx::query_as("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 HAVING max(observed_on) IS NOT NULL")
            .bind(series.metric())
            .fetch_optional(db)
            .await?;
    let start = fetch_start(latest.map(|r| r.0), series.first);
    let mut points = Vec::new();
    for (from, to) in windows(start, today, series.cycle) {
        points.extend(fetch(http, ecos_key, fred_key, series, from, to).await?);
    }
    if points.is_empty() {
        return Ok(0);
    }
    let dates: Vec<NaiveDate> = points.iter().map(|p| p.observed_on).collect();
    let values: Vec<Decimal> = points.iter().map(|p| p.value).collect();
    sqlx::query(
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT $1, d, v, now() FROM UNNEST($2::date[], $3::numeric[]) AS t(d, v)
         ON CONFLICT (metric, observed_on) DO UPDATE SET value = EXCLUDED.value, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(series.metric())
    .bind(&dates)
    .bind(&values)
    .execute(db)
    .await?;
    Ok(points.len())
}

/// sync_history_data. Saves what succeeds and fails at the end if any series
/// failed, so the scheduler retries.
pub async fn sync(db: &PgPool, http: &reqwest::Client, ecos_key: &str, fred_key: &str) -> anyhow::Result<()> {
    let today = crate::util::today_kst();
    let mut saved = 0;
    let mut failures = Vec::new();
    for series in HISTORY_SERIES {
        match sync_series(db, http, ecos_key, fred_key, series, today).await {
            Ok(n) => saved += n,
            Err(e) => failures.push(format!("{}: {e}", series.key)),
        }
    }
    println!("Saved {saved} history observation(s) for {} series.", HISTORY_SERIES.len() - failures.len());
    if !failures.is_empty() {
        anyhow::bail!("History data sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_are_unique_and_short() {
        for (i, a) in HISTORY_SERIES.iter().enumerate() {
            assert!(HISTORY_SERIES[i + 1..].iter().all(|b| b.key != a.key), "{}", a.key);
            assert!(a.metric().len() <= 32);
        }
    }

    #[test]
    fn backfills_then_refreshes_two_years() {
        let first = d(1964, 5);
        assert_eq!(fetch_start(None, first), first);
        assert_eq!(fetch_start(Some(d(2026, 11)), first), d(2024, 1));
        assert_eq!(fetch_start(Some(d(1965, 3)), first), first);
    }

    #[test]
    fn splits_daily_backfill() {
        let w = windows(d(1995, 1), NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(), Cycle::Daily);
        assert_eq!(w.len(), 8);
        assert_eq!(w[0].0, d(1995, 1));
        assert_eq!(w.last().unwrap().1, NaiveDate::from_ymd_opt(2026, 12, 6).unwrap());
        assert!(w.windows(2).all(|p| p[1].0 == p[0].1 + chrono::Duration::days(1)));
        assert_eq!(windows(d(1995, 1), d(2026, 1), Cycle::Monthly).len(), 1);
    }

    #[test]
    fn reads_monthly_and_annual_periods() {
        let mut payload = serde_json::json!({"StatisticSearch": {"row": [
            {"TIME": "199005", "DATA_VALUE": "715.2"},
            {"TIME": "1997", "DATA_VALUE": "376.31"}
        ]}})
        .as_object()
        .unwrap()
        .clone();
        normalize_periods(&mut payload);
        let points = parse_ecos(&payload).unwrap();
        assert_eq!(points[0].observed_on, d(1990, 5));
        assert_eq!(points[1].observed_on, d(1997, 1));
    }
}
