//! Exchange rate job, stored as `fx_<slug>` observations.
//!
//! - 한국수출입은행 환율정보 (data.go.kr 3068846): 매매기준율 of the day, one
//!   request per date for every currency, out around 11:00 KST on business
//!   days. 1,000 requests a day.
//! - 관세청 관세환율정보 (data.go.kr 15101230) for the currencies that list
//!   lacks: one rate a week, from Sunday, one request per week.
//!
//! The first run goes back two years (or as far as the rows of the source used
//! before) and then deletes those old rows; later runs add what is new.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::PgPool;

use super::applyhome::{parse_day, text};
use super::apt_trade::{parse_page_with, tag};
use super::macro_data::Point;
use super::{RETRY, request_text, us_feeds};
use crate::fx::{CURRENCIES, Currency, Quote};

pub const KEXIM_URL: &str = "https://oapi.koreaexim.go.kr/site/program/financial/exchangeJSON";
pub const CUSTOMS_URL: &str = "https://apis.data.go.kr/1220000/retrieveTrifFxrtInfo/getRetrieveTrifFxrtInfo";
/// `projects_macroobservation.source` of the rows.
pub const KEXIM: &str = "kexim";
pub const CUSTOMS: &str = "customs";
const BACKFILL_DAYS: i64 = 730;
/// Daily rates are read again this far back, for a day published late.
const REFRESH_DAYS: i64 = 5;
/// Business days saved at a time, so a cut-off backfill goes on from there.
const BATCH: usize = 20;

pub struct Keys<'a> {
    pub kexim: &'a str,
    pub data_go_kr: &'a str,
}

/// First day to request, from what the table holds: `latest` from this source,
/// `first` from any.
pub fn fetch_start(latest: Option<NaiveDate>, first: Option<NaiveDate>, today: NaiveDate) -> NaiveDate {
    let usual = today - Duration::days(BACKFILL_DAYS);
    match latest {
        Some(d) => d.min(today) - Duration::days(REFRESH_DAYS),
        None => first.map_or(usual, |f| f.min(usual)),
    }
}

/// Monday to Friday from `start` to `end`.
pub fn weekdays(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    start.iter_days().take_while(|d| *d <= end).filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun)).collect()
}

/// Sundays (first days of the customs weeks) still to request.
pub fn sundays(latest: Option<NaiveDate>, first: Option<NaiveDate>, today: NaiveDate) -> Vec<NaiveDate> {
    let sunday = |d: NaiveDate| d - Duration::days(d.weekday().num_days_from_sunday() as i64);
    let start = match latest {
        Some(d) => sunday(d) + Duration::weeks(1),
        None => sunday(fetch_start(None, first, today)),
    };
    start.iter_weeks().take_while(|d| *d <= today).collect()
}

/// `cur_unit` -> 매매기준율 of one day. Empty on days without rates.
pub fn parse_kexim(body: &str) -> Result<HashMap<String, Decimal>, String> {
    let rows: Vec<Value> = serde_json::from_str(body).map_err(|_| "Eximbank returned no JSON list.".to_string())?;
    let mut rates = HashMap::new();
    for row in &rows {
        match row["result"].as_i64() {
            Some(1) => {}
            Some(code) => {
                let why = match code {
                    2 => "wrong data code",
                    3 => "wrong or expired key",
                    4 => "daily request limit",
                    _ => "unknown",
                };
                return Err(format!("Eximbank returned result {code} ({why})."));
            }
            None => return Err("Eximbank returned an invalid row.".into()),
        }
        let Ok(rate) = text(row, "deal_bas_r").replace(',', "").parse::<Decimal>() else { continue };
        if rate > Decimal::ZERO {
            rates.insert(text(row, "cur_unit"), rate);
        }
    }
    if !rows.is_empty() && rates.is_empty() {
        return Err("Eximbank rows have no rates.".into());
    }
    Ok(rates)
}

/// Rates of one week for the weekly currencies, per [`Currency::unit`].
pub fn parse_customs(xml: &str) -> Result<Vec<(&'static Currency, Point)>, String> {
    let page = parse_page_with(xml, "Customs API", |item| {
        let code = tag(item, "currSgn")?;
        let cur = CURRENCIES.iter().find(|c| c.weekly() && c.code == code)?;
        let rate: Decimal = tag(item, "fxrt")?.replace(',', "").parse().ok().filter(|r| *r > Decimal::ZERO)?;
        Some((cur, Point { observed_on: parse_day(&tag(item, "aplyBgnDt")?)?, value: rate * Decimal::from(cur.unit) }))
    })?;
    if page.items > 0 && page.rows.is_empty() {
        return Err("Customs rates have none of the weekly currencies.".into());
    }
    Ok(page.rows)
}

/// What the table holds of one source's first currency: its newest row from
/// that source, and the oldest row from any.
async fn held(db: &PgPool, currencies: &[&'static Currency], source: &str) -> anyhow::Result<(Option<NaiveDate>, Option<NaiveDate>)> {
    Ok(sqlx::query_as(
        "SELECT max(observed_on) FILTER (WHERE source = $2), min(observed_on) FROM projects_macroobservation WHERE metric = $1",
    )
    .bind(currencies[0].metric())
    .bind(source)
    .fetch_one(db)
    .await?)
}

/// Points per currency, saved and emptied.
type Pending = HashMap<&'static str, Vec<Point>>;

async fn save(db: &PgPool, currencies: &[&'static Currency], source: &str, pending: &mut Pending) -> anyhow::Result<usize> {
    let mut saved = 0;
    for cur in currencies {
        if let Some(points) = pending.remove(cur.slug) {
            us_feeds::store(db, &cur.metric(), source, &points, false).await?;
            saved += points.len();
        }
    }
    Ok(saved)
}

/// Once a source has answered for every date, the rows its currencies have
/// from the source used before go. Returns currencies it has never quoted.
async fn drop_old(db: &PgPool, currencies: &[&'static Currency], source: &str) -> anyhow::Result<Vec<&'static str>> {
    let metrics: Vec<String> = currencies.iter().map(|c| c.metric()).collect();
    let filled: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT metric::text FROM projects_macroobservation WHERE metric = ANY($1) AND source = $2")
            .bind(&metrics)
            .bind(source)
            .fetch_all(db)
            .await?;
    let deleted =
        sqlx::query("DELETE FROM projects_macroobservation WHERE metric = ANY($1) AND source = ''").bind(&filled).execute(db).await?;
    if deleted.rows_affected() > 0 {
        println!("Replaced {} exchange rate(s) of the former source with {source}.", deleted.rows_affected());
    }
    Ok(currencies.iter().filter(|c| !filled.contains(&c.metric())).map(|c| c.code).collect())
}

fn listed(weekly: bool) -> Vec<&'static Currency> {
    CURRENCIES.iter().filter(|c| c.weekly() == weekly).collect()
}

async fn sync_daily(url: &str, db: &PgPool, http: &reqwest::Client, key: &str, today: NaiveDate) -> anyhow::Result<usize> {
    if key.is_empty() {
        anyhow::bail!("KOREAEXIM_API_KEY is not configured");
    }
    let currencies = listed(false);
    let (latest, first) = held(db, &currencies, KEXIM).await?;
    let (mut saved, mut pending, mut newest) = (0, Pending::new(), HashMap::new());
    for (i, day) in weekdays(fetch_start(latest, first, today), today).into_iter().enumerate() {
        let params = [("authkey", key.to_string()), ("searchdate", day.format("%Y%m%d").to_string()), ("data", "AP01".to_string())];
        let answer = request_text(|| http.get(url).query(&params), "Eximbank", RETRY).await.and_then(|body| parse_kexim(&body));
        let rates = match answer {
            Ok(rates) => rates,
            Err(e) => {
                // The next run starts from the last saved day, so no day is skipped.
                save(db, &currencies, KEXIM, &mut pending).await?;
                anyhow::bail!("{day}: {e}");
            }
        };
        for cur in &currencies {
            let Quote::Daily(unit) = cur.quote else { continue };
            if let Some(rate) = rates.get(unit) {
                pending.entry(cur.slug).or_default().push(Point { observed_on: day, value: *rate });
            }
        }
        if !rates.is_empty() {
            newest = rates;
        }
        if (i + 1) % BATCH == 0 {
            saved += save(db, &currencies, KEXIM, &mut pending).await?;
        }
    }
    saved += save(db, &currencies, KEXIM, &mut pending).await?;
    let mut missing = drop_old(db, &currencies, KEXIM).await?;
    // Quoted before, but no longer on the newest day.
    for cur in &currencies {
        if matches!(cur.quote, Quote::Daily(unit) if !newest.is_empty() && !newest.contains_key(unit)) && !missing.contains(&cur.code) {
            missing.push(cur.code);
        }
    }
    if !missing.is_empty() {
        anyhow::bail!("no rate for {}", missing.join(", "));
    }
    Ok(saved)
}

async fn sync_weekly(url: &str, db: &PgPool, http: &reqwest::Client, key: &str, today: NaiveDate) -> anyhow::Result<usize> {
    if key.is_empty() {
        anyhow::bail!("DATA_GO_KR_API_KEY is not configured");
    }
    let currencies = listed(true);
    let (latest, first) = held(db, &currencies, CUSTOMS).await?;
    let (mut saved, mut pending) = (0, Pending::new());
    let weeks = sundays(latest, first, today);
    for week in &weeks {
        let params = [
            ("serviceKey", key.to_string()),
            ("aplyBgnDt", week.format("%Y%m%d").to_string()),
            // 2: import rates, those used for taxable values.
            ("weekFxrtTpcd", "2".to_string()),
        ];
        let answer = request_text(|| http.get(url).query(&params), "Customs API", RETRY).await.and_then(|body| parse_customs(&body));
        match answer {
            Ok(rates) => {
                for (cur, point) in rates {
                    pending.entry(cur.slug).or_default().push(point);
                }
            }
            Err(e) => {
                save(db, &currencies, CUSTOMS, &mut pending).await?;
                anyhow::bail!("{week}: {e}");
            }
        }
    }
    saved += save(db, &currencies, CUSTOMS, &mut pending).await?;
    if weeks.is_empty() {
        return Ok(0);
    }
    let missing = drop_old(db, &currencies, CUSTOMS).await?;
    if !missing.is_empty() {
        anyhow::bail!("no rate for {}", missing.join(", "));
    }
    Ok(saved)
}

/// sync_exchange_rates.
pub async fn sync(db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>) -> anyhow::Result<()> {
    sync_from(KEXIM_URL, CUSTOMS_URL, db, http, keys).await
}

/// [`sync`] against other servers (tests). The two sources do not wait for
/// each other; it fails at the end if either did, so the scheduler retries.
pub async fn sync_from(kexim_url: &str, customs_url: &str, db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>) -> anyhow::Result<()> {
    let today = crate::util::today_kst();
    let mut failures = Vec::new();
    let results = [
        ("Eximbank", sync_daily(kexim_url, db, http, keys.kexim, today).await),
        ("Customs", sync_weekly(customs_url, db, http, keys.data_go_kr, today).await),
    ];
    for (source, result) in results {
        match result {
            Ok(n) => println!("{source}: saved {n} exchange rate observation(s)."),
            Err(e) => failures.push(format!("{source}: {e}")),
        }
    }
    if !failures.is_empty() {
        anyhow::bail!("Exchange rate sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn backfills_once_then_adds_new_days() {
        let today = d("2026-12-26");
        assert_eq!(fetch_start(None, None, today), today - Duration::days(730));
        assert_eq!(fetch_start(None, Some(d("2024-12-06")), today), d("2024-12-06"), "as far as the old rows go");
        assert_eq!(fetch_start(Some(d("2026-12-24")), Some(d("2024-12-06")), today), d("2026-12-19"));
        assert_eq!(weekdays(d("2026-12-24"), d("2026-12-29")), [d("2026-12-24"), d("2026-12-25"), d("2026-12-28"), d("2026-12-29")]);
    }

    #[test]
    fn asks_for_each_week_once() {
        let saturday = d("2026-12-26");
        assert_eq!(sundays(Some(d("2026-12-20")), None, saturday), []);
        assert_eq!(sundays(Some(d("2026-12-20")), None, d("2026-12-27")), [d("2026-12-27")]);
        assert_eq!(sundays(Some(d("2026-12-06")), None, saturday), [d("2026-12-13"), d("2026-12-20")]);
        let all = sundays(None, None, saturday);
        assert_eq!((all.len(), all[0], all[all.len() - 1]), (105, d("2024-12-22"), d("2026-12-20")));
        assert!(all.iter().all(|s| s.weekday() == Weekday::Sun));
    }

    #[test]
    fn reads_eximbank_rates() {
        let body = r#"[{"result":1,"cur_unit":"USD","ttb":"1,274.04","tts":"1,299.77","deal_bas_r":"1,286.91","cur_nm":"미국 달러"},
                       {"result":1,"cur_unit":"JPY(100)","deal_bas_r":"873.5","cur_nm":"일본 옌"},
                       {"result":1,"cur_unit":"KRW","deal_bas_r":"0","cur_nm":"한국 원"}]"#;
        let rates = parse_kexim(body).unwrap();
        assert_eq!(rates.get("USD").map(Decimal::to_string).as_deref(), Some("1286.91"));
        assert_eq!(rates.get("JPY(100)").map(Decimal::to_string).as_deref(), Some("873.5"));
        assert_eq!(rates.len(), 2, "zero is not a rate");
        assert!(parse_kexim("[]").unwrap().is_empty(), "weekends, holidays and mornings");
    }

    #[test]
    fn explains_eximbank_errors() {
        // The live answer to a wrong key (2026-12-26).
        let bad_key = r#"[{"result":3,"cur_unit":null,"ttb":null,"tts":null,"deal_bas_r":null,"cur_nm":null}]"#;
        assert_eq!(parse_kexim(bad_key).unwrap_err(), "Eximbank returned result 3 (wrong or expired key).");
        assert_eq!(parse_kexim(r#"[{"result":4}]"#).unwrap_err(), "Eximbank returned result 4 (daily request limit).");
        assert_eq!(parse_kexim("<html>").unwrap_err(), "Eximbank returned no JSON list.");
        assert_eq!(parse_kexim(r#"[{"result":1,"cur_unit":"KRW","deal_bas_r":"0"}]"#).unwrap_err(), "Eximbank rows have no rates.");
    }

    fn customs(items: &str) -> String {
        format!("<response><header><resultCode>00</resultCode></header><body><items>{items}</items></body></response>")
    }

    #[test]
    fn reads_customs_rates_per_shown_unit() {
        let item = |code: &str, rate: &str| {
            format!(
                "<item><aplyBgnDt>20261220</aplyBgnDt><cntySgn>XX</cntySgn><currSgn>{code}</currSgn><fxrt>{rate}</fxrt><imexTp>2</imexTp></item>"
            )
        };
        let xml = customs(&(item("USD", "1337.88") + &item("VND", "0.0513") + &item("TWD", "40.43")));
        let got = parse_customs(&xml).unwrap();
        let rows: Vec<(&str, NaiveDate, String)> =
            got.iter().map(|(c, p)| (c.code, p.observed_on, p.value.normalize().to_string())).collect();
        // VND is shown per 100; USD comes from the other source.
        assert_eq!(rows, [("VND", d("2026-12-20"), "5.13".to_string()), ("TWD", d("2026-12-20"), "40.43".to_string())]);
    }

    #[test]
    fn explains_customs_errors() {
        assert!(parse_customs(&customs("")).unwrap().is_empty());
        let other = customs("<item><aplyBgnDt>20261220</aplyBgnDt><currSgn>USD</currSgn><fxrt>1337.88</fxrt></item>");
        assert_eq!(parse_customs(&other).unwrap_err(), "Customs rates have none of the weekly currencies.");
        let denied = "<OpenAPI_ServiceResponse><cmmMsgHeader><returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg><returnReasonCode>30</returnReasonCode></cmmMsgHeader></OpenAPI_ServiceResponse>";
        assert_eq!(parse_customs(denied).unwrap_err(), "Customs API returned status 30 SERVICE_KEY_IS_NOT_REGISTERED_ERROR");
    }
}
