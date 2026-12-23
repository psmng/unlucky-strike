//! 아파트 전월세 job: 국토교통부 아파트 전월세 실거래가 (공공데이터포털,
//! 이용허락 제한 없음) per 시군구 and month into `projects_aptrent`, with
//! monthly statistics in `projects_aptrent_month`, then each district's
//! 전세가율 (전세 vs 매매 of the same complex and 전용면적) on
//! `projects_region`.
//!
//! Works like `apt_trade`: the last three months are re-read on every run
//! (contracts are reported up to 30 days late), older months are backfilled
//! newest first within a call budget and then re-read in turn, calls are
//! spaced out, a run stops at the first call still rate limited, a retry
//! continues where the failed run stopped, incomplete answers are refused,
//! and only rows that changed are written. The last [`MONTHS`] feed every
//! page; the ones before, back to [`HISTORY_FROM`], only the yearly 전세 prices
//! of the 단지 pages.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::{FromRow, PgPool, Row};

use super::applyhome::service_key;
use super::apt_trade::{
    FetchError, MAX_FAILURES_IN_ROW, Page, Plan, RECHECK, RECHECK_HISTORY, diff, fetch_month, int, median, month_start, months_since,
    parse_page_with, plausible, prune_table, resume, tag,
};

const RENT_URL: &str = "https://apis.data.go.kr/1613000/RTMSDataSvcAptRent/getRTMSDataSvcAptRent";
/// District-months read per night; the API has its own 10,000 calls a day.
/// Rents need more calls per month than sales (1,000 rows each), and a run of
/// this size takes about two hours, so it is done when the trades start at
/// 02:00. About 4,000 are left for the backfill, so all months since 2011
/// (some 48,000 district-months) take about twelve nights.
const CALL_BUDGET: usize = 5000;
/// Months every page works from, the current one included.
pub const MONTHS: u32 = 13;
/// First month kept: the ministry publishes 전월세 from here on.
pub const HISTORY_FROM: NaiveDate = NaiveDate::from_ymd_opt(2011, 1, 1).unwrap();
const REFRESH_MONTHS: u32 = 3;
/// Months of contracts compared for the 전세가율.
pub const RATIO_MONTHS: u32 = 6;

/// One rent contract as stored. Money in 만원.
#[derive(Debug, PartialEq, Eq, Hash, sqlx::FromRow)]
pub struct Rent {
    pub deal_date: NaiveDate,
    pub apt_name: String,
    pub dong: String,
    pub jibun: String,
    pub area: Decimal,
    pub floor: Option<i16>,
    pub deposit: i32,
    pub monthly_rent: i32,
    pub build_year: Option<i16>,
    pub renewal: bool,
    pub rr_used: bool,
    pub pre_deposit: Option<i32>,
    pub pre_monthly_rent: Option<i32>,
    pub term: String,
}

impl Rent {
    pub fn is_jeonse(&self) -> bool {
        self.monthly_rent == 0
    }
}

fn money(text: &str) -> Option<i32> {
    if text.trim().is_empty() {
        return None;
    }
    int(text).and_then(|v| i32::try_from(v).ok()).filter(|v| *v >= 0)
}

pub fn parse_rent(item: &str) -> Option<Rent> {
    let get = |name: &str| tag(item, name).map(|v| v.into_owned()).unwrap_or_default();
    let deal_date = NaiveDate::from_ymd_opt(int(&get("dealYear"))? as i32, int(&get("dealMonth"))? as u32, int(&get("dealDay"))? as u32)?;
    let deposit = money(&get("deposit")).unwrap_or(0);
    let monthly_rent = money(&get("monthlyRent")).unwrap_or(0);
    if deposit == 0 && monthly_rent == 0 {
        return None;
    }
    let area: Decimal = get("excluUseAr").parse().ok()?;
    let apt_name = get("aptNm");
    if apt_name.is_empty() {
        return None;
    }
    Some(Rent {
        deal_date,
        apt_name: crate::util::truncate_chars(&apt_name, 200),
        dong: crate::util::truncate_chars(&get("umdNm"), 60),
        jibun: crate::util::truncate_chars(&get("jibun"), 40),
        area: area.round_dp(2),
        floor: int(&get("floor")).and_then(|f| i16::try_from(f).ok()),
        build_year: int(&get("buildYear")).and_then(|y| i16::try_from(y).ok()).filter(|y| *y > 1900),
        renewal: get("contractType").contains("갱신"),
        rr_used: get("useRRRight").contains("사용"),
        pre_deposit: money(&get("preDeposit")),
        pre_monthly_rent: money(&get("preMonthlyRent")),
        term: crate::util::truncate_chars(&get("contractTerm"), 20),
        deposit,
        monthly_rent,
    })
}

pub fn parse_page(xml: &str) -> Result<Page<Rent>, String> {
    parse_page_with(xml, "전월세 API", parse_rent)
}

fn round(v: Option<f64>) -> Option<i32> {
    v.map(|v| v.round() as i32)
}

/// Statistics of one district-month.
#[derive(Debug, PartialEq, Default)]
pub struct MonthStats {
    pub contracts: i32,
    pub jeonse: i32,
    pub median_jeonse: Option<i32>,
    pub median_jeonse_pyeong: Option<i32>,
    pub wolse: i32,
    pub median_wolse_deposit: Option<i32>,
    pub median_monthly_rent: Option<i32>,
    pub renewals: i32,
    pub rr_used: i32,
}

pub fn month_stats(rents: &[&Rent]) -> MonthStats {
    let sorted = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v
    };
    let jeonse: Vec<&Rent> = rents.iter().copied().filter(|r| r.is_jeonse()).collect();
    let wolse: Vec<&Rent> = rents.iter().copied().filter(|r| !r.is_jeonse()).collect();
    let per_pyeong = sorted(
        jeonse
            .iter()
            .filter_map(|r| r.area.to_string().parse::<f64>().ok().filter(|a| *a > 0.0).map(|a| r.deposit as f64 / (a / 3.3058)))
            .collect(),
    );
    MonthStats {
        contracts: rents.len() as i32,
        jeonse: jeonse.len() as i32,
        median_jeonse: round(median(&sorted(jeonse.iter().map(|r| r.deposit as f64).collect()))),
        median_jeonse_pyeong: round(median(&per_pyeong)),
        wolse: wolse.len() as i32,
        median_wolse_deposit: round(median(&sorted(wolse.iter().map(|r| r.deposit as f64).collect()))),
        median_monthly_rent: round(median(&sorted(wolse.iter().map(|r| r.monthly_rent as f64).collect()))),
        renewals: rents.iter().filter(|r| r.renewal).count() as i32,
        rr_used: rents.iter().filter(|r| r.rr_used).count() as i32,
    }
}

/// Bring one district-month in line with what the API returned now; see
/// `apt_trade::save_month`.
pub async fn save_month(db: &PgPool, region: &str, month: NaiveDate, rents: &[Rent]) -> anyhow::Result<Option<usize>> {
    let next = month_start(month + Duration::days(40), 0);
    let rents: Vec<&Rent> = rents.iter().filter(|r| r.deal_date >= month && r.deal_date < next).collect();
    let mut tx = db.begin().await?;
    let stored = sqlx::query(
        "SELECT id, deal_date, apt_name, dong, jibun, area, floor, deposit, monthly_rent, build_year, renewal, rr_used, pre_deposit,
                pre_monthly_rent, term
         FROM projects_aptrent WHERE region_code = $1 AND deal_date >= $2 AND deal_date < $3",
    )
    .bind(region)
    .bind(month)
    .bind(next)
    .fetch_all(&mut *tx)
    .await?;
    if !plausible(stored.len(), rents.len()) {
        return Ok(None);
    }
    let stored = stored.iter().map(|r| Ok((r.try_get("id")?, Rent::from_row(r)?))).collect::<sqlx::Result<Vec<_>>>()?;
    let (gone, new) = diff(stored, &rents);
    if !gone.is_empty() {
        sqlx::query("DELETE FROM projects_aptrent WHERE id = ANY($1)").bind(&gone).execute(&mut *tx).await?;
    }
    if !new.is_empty() {
        sqlx::query(
            "INSERT INTO projects_aptrent (region_code, deal_date, apt_name, dong, jibun, area, floor, deposit, monthly_rent, build_year,
               renewal, rr_used, pre_deposit, pre_monthly_rent, term)
             SELECT $1, d, n, g, j, a, f, p, m, y, rn, ru, pd, pm, t
             FROM UNNEST($2::date[], $3::text[], $4::text[], $5::text[], $6::numeric[], $7::int2[], $8::int4[], $9::int4[], $10::int2[],
                         $11::bool[], $12::bool[], $13::int4[], $14::int4[], $15::text[])
               AS x(d, n, g, j, a, f, p, m, y, rn, ru, pd, pm, t)",
        )
        .bind(region)
        .bind(new.iter().map(|r| r.deal_date).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.apt_name.as_str()).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.dong.as_str()).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.jibun.as_str()).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.area).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.floor).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.deposit).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.monthly_rent).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.build_year).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.renewal).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.rr_used).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.pre_deposit).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.pre_monthly_rent).collect::<Vec<_>>())
        .bind(new.iter().map(|r| r.term.as_str()).collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?;
    }
    let s = month_stats(&rents);
    sqlx::query(
        "INSERT INTO projects_aptrent_month (region_code, deal_month, contracts, jeonse, median_jeonse, median_jeonse_pyeong, wolse,
           median_wolse_deposit, median_monthly_rent, renewals, rr_used, fetched_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, now())
         ON CONFLICT (region_code, deal_month) DO UPDATE SET contracts = EXCLUDED.contracts, jeonse = EXCLUDED.jeonse,
           median_jeonse = EXCLUDED.median_jeonse, median_jeonse_pyeong = EXCLUDED.median_jeonse_pyeong, wolse = EXCLUDED.wolse,
           median_wolse_deposit = EXCLUDED.median_wolse_deposit, median_monthly_rent = EXCLUDED.median_monthly_rent,
           renewals = EXCLUDED.renewals, rr_used = EXCLUDED.rr_used, fetched_at = EXCLUDED.fetched_at",
    )
    .bind(region)
    .bind(month)
    .bind(s.contracts)
    .bind(s.jeonse)
    .bind(s.median_jeonse)
    .bind(s.median_jeonse_pyeong)
    .bind(s.wolse)
    .bind(s.median_wolse_deposit)
    .bind(s.median_monthly_rent)
    .bind(s.renewals)
    .bind(s.rr_used)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(gone.len() + new.len()))
}

/// Per-complex 전세가율 rows: complexes with both sales and 전세 contracts
/// of the same 전용면적 since `since`. Ratios outside 10-150% (data errors,
/// mismatched units) are left out. `region` None means every district.
pub const COMPLEX_RATIO_SQL: &str = "
    WITH s AS (
      SELECT region_code, apt_name, dong, area, percentile_cont(0.5) WITHIN GROUP (ORDER BY price) AS price, count(*) AS n
      FROM projects_apttrade WHERE deal_date >= $1 AND NOT cancelled AND ($2::text IS NULL OR region_code = $2)
      GROUP BY 1, 2, 3, 4),
    j AS (
      SELECT region_code, apt_name, dong, area, percentile_cont(0.5) WITHIN GROUP (ORDER BY deposit) AS deposit, count(*) AS n
      FROM projects_aptrent WHERE deal_date >= $1 AND monthly_rent = 0 AND ($2::text IS NULL OR region_code = $2)
      GROUP BY 1, 2, 3, 4)
    SELECT s.region_code, s.apt_name, s.dong, s.area, s.price, s.n, j.deposit, j.n, j.deposit / s.price * 100 AS ratio
    FROM s JOIN j USING (region_code, apt_name, dong, area)
    WHERE s.price > 0 AND j.deposit / s.price BETWEEN 0.1 AND 1.5";

/// Set every district's 전세가율 from the last [`RATIO_MONTHS`] months.
pub async fn update_jeonse_ratios(db: &PgPool, today: NaiveDate) -> anyhow::Result<()> {
    let since = month_start(today, RATIO_MONTHS);
    let sql = format!(
        "WITH pairs AS ({COMPLEX_RATIO_SQL}),
              agg AS (SELECT region_code, percentile_cont(0.5) WITHIN GROUP (ORDER BY ratio) AS ratio, count(*) AS n FROM pairs GROUP BY 1)
         UPDATE projects_region r SET jeonse_ratio = round(agg.ratio::numeric, 1), jeonse_ratio_pairs = agg.n
         FROM agg WHERE agg.region_code = r.code"
    );
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE projects_region SET jeonse_ratio = NULL, jeonse_ratio_pairs = NULL").execute(&mut *tx).await?;
    sqlx::query(sqlx::AssertSqlSafe(sql)).bind(since).bind(None::<String>).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Delete what is no longer kept, see `apt_trade::prune_table`.
pub async fn prune(db: &PgPool, today: NaiveDate) -> sqlx::Result<()> {
    prune_table(db, "projects_aptrent", HISTORY_FROM, month_start(today, MONTHS - 1)).await
}

/// sync_apt_rents.
pub async fn sync(db: &PgPool, http: &reqwest::Client, api_key: &str) -> anyhow::Result<()> {
    if api_key.is_empty() {
        anyhow::bail!("Missing required environment variable: DATA_GO_KR_API_KEY");
    }
    let key = service_key(api_key);
    // Both jobs refresh the 시군구 list (at most weekly), so whichever runs
    // first after a 행정구역 change switches both to the new codes.
    super::apt_trade::refresh_regions(db, http, &key).await?;
    let today = crate::util::today_kst();
    let recent = month_start(today, MONTHS - 1);
    let regions: Vec<(String,)> = sqlx::query_as("SELECT code FROM projects_region WHERE active ORDER BY code").fetch_all(db).await?;
    let regions: Vec<String> = regions.into_iter().map(|r| r.0).collect();
    let fetched_at: Vec<(String, NaiveDate, DateTime<Utc>)> =
        sqlx::query_as("SELECT region_code, deal_month, fetched_at FROM projects_aptrent_month WHERE deal_month >= $1")
            .bind(HISTORY_FROM)
            .fetch_all(db)
            .await?;
    let done = resume(db, "sync_apt_rents", &fetched_at).await?;
    let plan = Plan {
        regions: &regions,
        fetched_at: &fetched_at,
        done: &done,
        today,
        budget: CALL_BUDGET,
        refresh: REFRESH_MONTHS,
        keep: MONTHS,
        recheck: RECHECK,
        history: months_since(HISTORY_FROM, today),
        recheck_history: RECHECK_HISTORY,
    };
    let (mut saved_months, mut read, mut written, mut failures_in_row) = (0, 0, 0, 0);
    let (mut history_months, mut history_rows) = (0, 0);
    let mut failures = Vec::new();
    for (region, month) in plan.months() {
        match fetch_month(http, RENT_URL, "전월세 API", &key, (&region, month), parse_page).await {
            Ok(rents) => {
                failures_in_row = 0;
                match save_month(db, &region, month, &rents).await? {
                    Some(rows) => written += rows,
                    None => {
                        failures.push(format!("{region} {}: empty answer for a month with contracts; kept them", month.format("%Y-%m")))
                    }
                }
                saved_months += 1;
                read += rents.len();
                if month < recent {
                    history_months += 1;
                    history_rows += rents.len();
                }
            }
            // No reason to retry the whole run or to alert, see `apt_trade`.
            Err(FetchError::Incomplete(e)) if month < recent => {
                failures_in_row = 0;
                println!("{region} {}: {e}; asking again on the next run", month.format("%Y-%m"));
            }
            // The API works, so the other months are still worth reading.
            Err(FetchError::Incomplete(e)) => {
                failures_in_row = 0;
                failures.push(format!("{region} {}: {e}; kept the stored rows", month.format("%Y-%m")));
            }
            Err(FetchError::Api(e)) => {
                failures_in_row += 1;
                let rate_limited = e.contains("HTTP 429");
                failures.push(format!("{region} {}: {e}", month.format("%Y-%m")));
                if rate_limited || failures_in_row >= MAX_FAILURES_IN_ROW {
                    break;
                }
            }
        }
    }
    prune(db, today).await?;
    // Also when nothing was left to fetch: the unfinished run may have
    // stopped just before this.
    if saved_months > 0 || failures.is_empty() {
        update_jeonse_ratios(db, today).await?;
    }
    println!(
        "Read {read} apartment rent contract(s) in {saved_months} district-month(s); {written} row(s) changed. \
         Older than 13 months: {history_rows} contract(s) in {history_months} of those district-month(s)."
    );
    if !failures.is_empty() {
        let shown: Vec<&String> = failures.iter().take(5).collect();
        anyhow::bail!("Apartment rent sync failed for {} district-month(s): {:?}", failures.len(), shown);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Field names and formats as the API answers (2015 contracts have the
    // newer fields empty or a single space).
    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><response><header><resultCode>000</resultCode><resultMsg>OK</resultMsg></header><body><items>
<item><aptNm>송림아마레스아파트</aptNm><buildYear>2003</buildYear><contractTerm/><contractType> </contractType><dealDay>15</dealDay><dealMonth>12</dealMonth><dealYear>2015</dealYear><deposit>33,000</deposit><excluUseAr>75.62</excluUseAr><floor>5</floor><jibun>2-12</jibun><monthlyRent>0</monthlyRent><preDeposit/><preMonthlyRent/><sggCd>11110</sggCd><umdNm>명륜1가</umdNm><useRRRight> </useRRRight></item>
<item><aptNm>은마</aptNm><buildYear>1979</buildYear><contractTerm>26.12~28.12</contractTerm><contractType>갱신</contractType><dealDay>2</dealDay><dealMonth>12</dealMonth><dealYear>2026</dealYear><deposit>50,000</deposit><excluUseAr>84.43</excluUseAr><floor>9</floor><jibun>316</jibun><monthlyRent>120</monthlyRent><preDeposit>45,000</preDeposit><preMonthlyRent>110</preMonthlyRent><sggCd>11680</sggCd><umdNm>대치동</umdNm><useRRRight>사용</useRRRight></item>
<item><aptNm>빈값</aptNm><dealDay>2</dealDay><dealMonth>12</dealMonth><dealYear>2026</dealYear><deposit>0</deposit><monthlyRent>0</monthlyRent><excluUseAr>59</excluUseAr></item>
</items><numOfRows>1000</numOfRows><pageNo>1</pageNo><totalCount>3</totalCount></body></response>"#;

    #[test]
    fn parses_rents() {
        let Page { rows: rents, items, total } = parse_page(SAMPLE).unwrap();
        assert_eq!((rents.len(), items, total), (2, 3, Some(3)));
        let a = &rents[0];
        assert_eq!((a.deposit, a.monthly_rent, a.renewal, a.rr_used, a.pre_deposit), (33000, 0, false, false, None));
        assert!(a.is_jeonse() && a.term.is_empty());
        let b = &rents[1];
        assert_eq!((b.deposit, b.monthly_rent, b.pre_deposit, b.pre_monthly_rent), (50000, 120, Some(45000), Some(110)));
        assert!(b.renewal && b.rr_used && !b.is_jeonse());
        assert_eq!(b.term, "26.12~28.12");
        assert_eq!(b.deal_date, NaiveDate::from_ymd_opt(2026, 12, 2).unwrap());
        let err = parse_page("<response><header><resultCode>22</resultCode></header></response>").unwrap_err();
        assert_eq!(err, "전월세 API returned status 22");
    }

    #[test]
    fn month_statistics() {
        let rents = parse_page(SAMPLE).unwrap().rows;
        let refs: Vec<&Rent> = rents.iter().collect();
        let s = month_stats(&refs);
        assert_eq!((s.contracts, s.jeonse, s.wolse, s.renewals, s.rr_used), (2, 1, 1, 1, 1));
        assert_eq!((s.median_jeonse, s.median_wolse_deposit, s.median_monthly_rent), (Some(33000), Some(50000), Some(120)));
        // 33,000 / (75.62 / 3.3058)
        assert_eq!(s.median_jeonse_pyeong, Some(1443));
        assert_eq!(month_stats(&[]), MonthStats::default());
    }
}
