//! Exchange rate job, stored as `fx_<slug>` observations.
//!
//! - 한국수출입은행 환율정보 (data.go.kr 3068846): 매매기준율 of the day, one
//!   request per date for every currency, out around 11:00 KST on business
//!   days. 1,000 requests a day.
//! - Banca d'Italia (Bank of Italy) for five currencies that list lacks: its
//!   daily rates per euro, of which the won's is divided by the currency's. One
//!   request per currency for any period, no key, out shortly after 16:00 CET on
//!   TARGET business days. Free reuse with the source named; a calculated rate
//!   must be shown as such, not as the bank's.
//! - 관세청 관세환율정보 (data.go.kr 15101230) for the rouble, which neither
//!   quotes: one rate a week, from Sunday, one request per week.
//!
//! The first run goes back two years (or as far as the rows of the source used
//! before) and then deletes those old rows; later runs add what is new.

use std::collections::{BTreeMap, HashMap};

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
pub const ITALY_URL: &str = "https://tassidicambio.bancaditalia.it/terzevalute-wf-web/rest/v1.0/dailyTimeSeries";
pub const CUSTOMS_URL: &str = "https://apis.data.go.kr/1220000/retrieveTrifFxrtInfo/getRetrieveTrifFxrtInfo";
/// `projects_macroobservation.source` of the rows.
pub const KEXIM: &str = "kexim";
pub const ITALY: &str = "bancaditalia";
pub const CUSTOMS: &str = "customs";
const BACKFILL_DAYS: i64 = 730;
/// Daily rates are read again this far back, for a day published late.
const REFRESH_DAYS: i64 = 5;
/// Business days saved at a time, so a cut-off backfill goes on from there.
const BATCH: usize = 20;

/// Addresses of the three sources (tests use local servers).
pub struct Urls<'a> {
    pub kexim: &'a str,
    pub italy: &'a str,
    pub customs: &'a str,
}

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

/// Day -> units of one currency per euro. Days without a rate ("N.A.") are
/// left out; the list is empty when the period has none.
pub fn parse_per_euro(body: &str) -> Result<BTreeMap<NaiveDate, Decimal>, String> {
    let payload: Value = serde_json::from_str(body).map_err(|_| "Bank of Italy returned invalid JSON.")?;
    let rows = payload["rates"].as_array().ok_or("Bank of Italy returned no rate list.")?;
    let mut rates = BTreeMap::new();
    for row in rows {
        if text(row, "exchangeConvention") != "Foreign currency amount for 1 Euro." {
            return Err("Bank of Italy rates are not per euro.".into());
        }
        let day: NaiveDate = text(row, "referenceDate").parse().map_err(|_| "Bank of Italy returned an invalid date.")?;
        if let Some(rate) = text(row, "avgRate").parse::<Decimal>().ok().filter(|r| *r > Decimal::ZERO) {
            rates.insert(day, rate);
        }
    }
    Ok(rates)
}

/// Won per `unit` of a currency, on the days both have a rate per euro.
pub fn cross(won: &BTreeMap<NaiveDate, Decimal>, other: &BTreeMap<NaiveDate, Decimal>, unit: u32) -> Vec<Point> {
    other
        .iter()
        .filter_map(|(day, per_euro)| {
            let value = (won.get(day)? * Decimal::from(unit) / per_euro).round_dp(6);
            Some(Point { observed_on: *day, value })
        })
        .collect()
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

/// What the table holds of one currency: its newest row from `source`, and
/// the oldest row from any.
async fn held(db: &PgPool, currency: &Currency, source: &str) -> anyhow::Result<(Option<NaiveDate>, Option<NaiveDate>)> {
    Ok(sqlx::query_as(
        "SELECT max(observed_on) FILTER (WHERE source = $2), min(observed_on) FROM projects_macroobservation WHERE metric = $1",
    )
    .bind(currency.metric())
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
/// from the sources used before go. Returns currencies it has never quoted.
async fn drop_old(db: &PgPool, currencies: &[&'static Currency], source: &str) -> anyhow::Result<Vec<&'static str>> {
    let metrics: Vec<String> = currencies.iter().map(|c| c.metric()).collect();
    let filled: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT metric::text FROM projects_macroobservation WHERE metric = ANY($1) AND source = $2")
            .bind(&metrics)
            .bind(source)
            .fetch_all(db)
            .await?;
    let deleted = sqlx::query("DELETE FROM projects_macroobservation WHERE metric = ANY($1) AND source <> $2")
        .bind(&filled)
        .bind(source)
        .execute(db)
        .await?;
    if deleted.rows_affected() > 0 {
        println!("Replaced {} exchange rate(s) of former sources with {source}.", deleted.rows_affected());
    }
    Ok(currencies.iter().filter(|c| !filled.contains(&c.metric())).map(|c| c.code).collect())
}

fn listed(quoted: fn(Quote) -> bool) -> Vec<&'static Currency> {
    CURRENCIES.iter().filter(|c| quoted(c.quote)).collect()
}

async fn sync_daily(url: &str, db: &PgPool, http: &reqwest::Client, key: &str, today: NaiveDate) -> anyhow::Result<usize> {
    if key.is_empty() {
        anyhow::bail!("KOREAEXIM_API_KEY is not configured");
    }
    let currencies = listed(|q| matches!(q, Quote::Daily(_)));
    let (latest, first) = held(db, currencies[0], KEXIM).await?;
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

async fn sync_per_euro(url: &str, db: &PgPool, http: &reqwest::Client, today: NaiveDate) -> anyhow::Result<usize> {
    let currencies = listed(|q| q == Quote::PerEuro);
    let read = async |code: &str, start: NaiveDate| {
        let params = [
            ("startDate", start.to_string()),
            ("endDate", today.to_string()),
            ("baseCurrencyIsoCode", code.to_string()),
            ("currencyIsoCode", "EUR".to_string()),
            ("lang", "en".to_string()),
        ];
        // Without this header it answers in CSV.
        let ask = || http.get(url).query(&params).header("Accept", "application/json");
        request_text(ask, "Bank of Italy", RETRY).await.and_then(|body| parse_per_euro(&body)).map_err(anyhow::Error::msg)
    };
    let mut starts = Vec::new();
    for cur in &currencies {
        let (latest, first) = held(db, cur, ITALY).await?;
        starts.push(fetch_start(latest, first, today));
    }
    let won = read("KRW", starts.iter().copied().min().unwrap_or(today)).await?;
    let (mut saved, mut pending, mut failures, mut missing) = (0, Pending::new(), Vec::new(), Vec::new());
    for (cur, start) in currencies.iter().zip(starts) {
        match read(cur.code, start).await.map(|rates| cross(&won, &rates, cur.unit)) {
            // Every period asked for reaches back to a day that had a rate.
            Ok(points) if points.is_empty() => missing.push(cur.code),
            Ok(points) => {
                pending.insert(cur.slug, points);
                saved += save(db, &[*cur], ITALY, &mut pending).await?;
                drop_old(db, &[*cur], ITALY).await?;
            }
            Err(e) => failures.push(format!("{}: {e}", cur.code)),
        }
    }
    if !missing.is_empty() {
        failures.push(format!("no rate for {}", missing.join(", ")));
    }
    if !failures.is_empty() {
        anyhow::bail!("{}", failures.join("; "));
    }
    Ok(saved)
}

async fn sync_weekly(url: &str, db: &PgPool, http: &reqwest::Client, key: &str, today: NaiveDate) -> anyhow::Result<usize> {
    if key.is_empty() {
        anyhow::bail!("DATA_GO_KR_API_KEY is not configured");
    }
    let currencies = listed(|q| q == Quote::Weekly);
    let (latest, first) = held(db, currencies[0], CUSTOMS).await?;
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
    sync_from(&Urls { kexim: KEXIM_URL, italy: ITALY_URL, customs: CUSTOMS_URL }, db, http, keys).await
}

/// [`sync`] against other servers (tests). The sources do not wait for
/// each other; it fails at the end if one of them did, so the scheduler retries.
pub async fn sync_from(urls: &Urls<'_>, db: &PgPool, http: &reqwest::Client, keys: &Keys<'_>) -> anyhow::Result<()> {
    let today = crate::util::today_kst();
    let mut failures = Vec::new();
    let results = [
        ("Eximbank", sync_daily(urls.kexim, db, http, keys.kexim, today).await),
        ("Bank of Italy", sync_per_euro(urls.italy, db, http, today).await),
        ("Customs", sync_weekly(urls.customs, db, http, keys.data_go_kr, today).await),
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
        let xml = customs(&(item("USD", "1337.88") + &item("RUB", "17.02") + &item("TWD", "40.43")));
        let got = parse_customs(&xml).unwrap();
        let rows: Vec<(&str, NaiveDate, String)> =
            got.iter().map(|(c, p)| (c.code, p.observed_on, p.value.normalize().to_string())).collect();
        assert_eq!(rows, [("RUB", d("2026-12-20"), "17.02".to_string())], "the others come from the other sources");
    }

    /// An answer of the live service (2026-12-26), its long notice cut.
    fn per_euro(rates: &str) -> String {
        format!(r#"{{"resultsInfo":{{"totalRecords":2,"currency":"Dong","isoCode":"VND","notice":"DISCLAIMER"}},"rates":[{rates}]}}"#)
    }

    #[test]
    fn reads_rates_per_euro() {
        let day = |date: &str, rate: &str| {
            format!(r#"{{"referenceDate":"{date}","avgRate":"{rate}","exchangeConvention":"Foreign currency amount for 1 Euro."}}"#)
        };
        let got = parse_per_euro(&per_euro(&[day("2026-12-23", "N.A."), day("2026-12-24", "27838")].join(","))).unwrap();
        assert_eq!(got.into_iter().collect::<Vec<_>>(), [(d("2026-12-24"), Decimal::from(27838))], "a day without a rate is left out");
        assert!(parse_per_euro(&per_euro("")).unwrap().is_empty(), "weekends and holidays");
        assert_eq!(parse_per_euro(r#"{"error": "x"}"#).unwrap_err(), "Bank of Italy returned no rate list.");
        // Turned around, the figures would be wrong without looking wrong.
        let turned = day("2026-12-24", "0.00003592").replace("Foreign currency amount for 1 Euro.", "Euro amount for 1 unit.");
        assert_eq!(parse_per_euro(&per_euro(&turned)).unwrap_err(), "Bank of Italy rates are not per euro.");
    }

    #[test]
    fn crosses_two_euro_rates_of_the_same_day() {
        let day = |date: &str, rate: &str| (d(date), rate.parse::<Decimal>().unwrap());
        let won = BTreeMap::from([day("2026-12-23", "1429.46"), day("2026-12-24", "1427.52")]);
        let dong = BTreeMap::from([day("2026-12-22", "27918"), day("2026-12-24", "27838")]);
        let points = cross(&won, &dong, 100);
        let rows: Vec<(NaiveDate, String)> = points.iter().map(|p| (p.observed_on, p.value.to_string())).collect();
        assert_eq!(rows, [(d("2026-12-24"), "5.127955".to_string())], "a day only one of them has is left out");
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
