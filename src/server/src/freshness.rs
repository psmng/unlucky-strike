//! How old each stored finance series may get before it counts as late.
//!
//! A sync job can succeed and still bring nothing new (the source stopped
//! publishing, or renamed an item), so a green job is not enough: this looks
//! at the date of the newest value itself. Late series are marked on the
//! finance hub and the home page, and alerted on Discord (`jobs::alerts`).
//!
//! Limits are the longest gap each source's normal schedule leaves, plus two
//! or three days, so a normal weekend, holiday or weekly release stays quiet.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use crate::holidays;

/// Extra business days allowed when Korean holidays between the two dates are
/// unknown (no table for that year in `holidays`): 추석 or 설날 takes three.
const UNKNOWN_HOLIDAYS: i64 = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    /// Korean business days after the newest value's date.
    Korea(i64),
    /// Weekdays (US sources; their single holidays fit in the margin).
    Weekdays(i64),
    /// Calendar days (monthly series, dated the first of their month).
    Days(i64),
}

pub struct Group {
    /// Alert key suffix: "data:<key>".
    pub key: &'static str,
    pub name: &'static str,
    /// Job that collects it. While that job fails, its own alert speaks.
    pub job: &'static str,
    pub limit: Limit,
    pub metrics: &'static [&'static str],
}

pub static GROUPS: &[Group] = &[
    // 매매기준율 of the day, collected at 12:00 and 16:00 KST.
    Group {
        key: "fx",
        name: "환율",
        job: "sync_exchange_rates",
        limit: Limit::Korea(4),
        metrics: &["fx_usd", "fx_jpy", "fx_eur", "fx_cny", "fx_gbp", "fx_aud", "fx_hkd"],
    },
    // One rate a week, from Sunday.
    Group {
        key: "fx_weekly",
        name: "주간 환율(관세청)",
        job: "sync_exchange_rates",
        limit: Limit::Days(9),
        metrics: &["fx_vnd", "fx_twd", "fx_php", "fx_inr"],
    },
    // The previous business day's close, in ECOS during the next day.
    Group {
        key: "kr_rates",
        name: "한국 금리",
        job: "sync_interest_rates",
        limit: Limit::Korea(4),
        metrics: &[
            "ir_base",
            "ir_call",
            "ir_cd91",
            "ir_ktb1",
            "ir_ktb2",
            "ir_ktb3",
            "ir_ktb5",
            "ir_ktb10",
            "ir_ktb20",
            "ir_ktb30",
            "ir_corp_aa",
            "ir_corp_bbb",
        ],
    },
    // Published after 13:00 KST on the next business day or the one after.
    Group {
        key: "stocks",
        name: "코스피·코스닥",
        job: "sync_stock_index",
        limit: Limit::Korea(5),
        metrics: &["mk_kospi", "mk_kosdaq", "mk_kospi_value", "mk_kosdaq_value"],
    },
    Group {
        key: "funds",
        name: "증시 자금 동향",
        job: "sync_market_funds",
        limit: Limit::Korea(5),
        metrics: &["mf_deposit", "mf_margin_loan", "mf_securities_loan", "mf_stock_loan"],
    },
    Group { key: "gold", name: "금 시세", job: "sync_gold_price", limit: Limit::Korea(5), metrics: &["gk_close"] },
    // Treasury yields the same evening, the federal funds rate on the next US
    // business day.
    Group {
        key: "us_rates",
        name: "미국 금리",
        job: "sync_market_data",
        limit: Limit::Weekdays(6),
        metrics: &["us_fed_upper", "us_effr", "us_t3m", "us_t1y", "us_t2y", "us_t5y", "us_t10y", "us_t30y"],
    },
    // EIA spot prices come out on Wednesdays, H.10 dollar indices on
    // Mondays: up to 7 weekdays old just before the next release.
    Group { key: "oil", name: "국제유가", job: "sync_market_data", limit: Limit::Weekdays(10), metrics: &["wti_oil", "brent_oil"] },
    Group {
        key: "dollar",
        name: "달러지수",
        job: "sync_market_data",
        limit: Limit::Weekdays(10),
        metrics: &["us_dollar_broad", "us_dollar_afe"],
    },
    // Out at the end of the next month: about 90 days after the first of
    // the month they cover.
    Group {
        key: "bank_rates",
        name: "은행 평균 금리",
        job: "sync_interest_rates",
        limit: Limit::Days(100),
        metrics: &["ir_deposit", "ir_mortgage", "ir_credit", "ir_household"],
    },
    // Balance of payments: the second week of the month after next, about 100
    // days after the first of the month before.
    Group {
        key: "foreign_flows",
        name: "외국인 증권자금",
        job: "sync_interest_rates",
        limit: Limit::Days(110),
        metrics: &["ff_stocks", "ff_bonds"],
    },
    // CPI and jobs by the middle of the next month, PCE by its end.
    Group {
        key: "us_monthly",
        name: "미국 물가·고용",
        job: "sync_market_data",
        limit: Limit::Days(100),
        metrics: &["us_cpi", "us_core_cpi", "us_pce", "us_core_pce", "us_unrate", "us_payrolls"],
    },
    // Out in the third week of the next month: about 80 days after the first
    // of the month before.
    Group {
        key: "reer",
        name: "실질실효환율(BIS)",
        job: "sync_world_data",
        limit: Limit::Days(95),
        metrics: &["reer_kr", "reer_jp", "reer_us", "reer_cn", "reer_xm"],
    },
    // The BIS adds the last days about once a week.
    Group {
        key: "world_policy",
        name: "주요국 기준금리(BIS)",
        job: "sync_world_data",
        limit: Limit::Days(30),
        metrics: &["pr_jp", "pr_xm", "pr_gb"],
    },
    // Quarterly: out five to nine months after the first day of the quarter,
    // and the next one three months later.
    Group {
        key: "world_housing",
        name: "세계 집값·가계부채(BIS)",
        job: "sync_world_data",
        limit: Limit::Days(380),
        metrics: &["hpr_kr", "hpr_us", "hpr_jp", "hhd_kr", "hhd_us", "hhd_jp"],
    },
    // Tuesday's positions come out on Friday, some days later around US holidays.
    Group {
        key: "futures",
        name: "통화선물 포지션(CFTC)",
        job: "sync_world_data",
        limit: Limit::Days(18),
        metrics: &["cot_jpy", "cot_eur", "cot_gbp"],
    },
];

fn weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

fn korean_holiday(d: NaiveDate) -> bool {
    holidays::table(d.year()).is_some_and(|t| t.iter().any(|h| (h.month, h.day) == (d.month(), d.day())))
}

impl Limit {
    /// Days of this kind after `last`, up to and including `today`.
    pub fn age(self, last: NaiveDate, today: NaiveDate) -> i64 {
        let days = (today - last).num_days().max(0);
        let count = |open: fn(NaiveDate) -> bool| (1..=days).filter(|n| open(last + Duration::days(*n))).count() as i64;
        match self {
            Limit::Days(_) => days,
            Limit::Weekdays(_) => count(|d| !weekend(d)),
            Limit::Korea(_) => count(|d| !weekend(d) && !korean_holiday(d)),
        }
    }

    pub fn allowed(self, last: NaiveDate, today: NaiveDate) -> i64 {
        match self {
            Limit::Days(n) | Limit::Weekdays(n) => n,
            Limit::Korea(n) => {
                let known = [last, today].iter().all(|d| holidays::table(d.year()).is_some());
                n + if known { 0 } else { UNKNOWN_HOLIDAYS }
            }
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Limit::Korea(_) => "영업일",
            Limit::Weekdays(_) => "평일",
            Limit::Days(_) => "날짜",
        }
    }
}

impl Group {
    pub fn is_late(&self, last: NaiveDate, today: NaiveDate) -> bool {
        self.limit.age(last, today) > self.limit.allowed(last, today)
    }

    /// For the alert: "마지막 값 2026-12-10, 영업일 기준 8일 지남 (허용 5일)".
    pub fn describe(&self, last: NaiveDate, today: NaiveDate) -> String {
        format!(
            "마지막 값 {last}, {} 기준 {}일 지남 (허용 {}일)",
            self.limit.unit(),
            self.limit.age(last, today),
            self.limit.allowed(last, today)
        )
    }
}

/// Whether the newest value of `metric` is older than its source's schedule
/// explains. Metrics that are not watched are never late.
pub fn is_late(metric: &str, last: NaiveDate, today: NaiveDate) -> bool {
    GROUPS.iter().find(|g| g.metrics.contains(&metric)).is_some_and(|g| g.is_late(last, today))
}

/// The date of the newest value of every watched metric that has one.
pub async fn latest(db: &sqlx::PgPool) -> anyhow::Result<Vec<(String, NaiveDate)>> {
    let metrics: Vec<&str> = GROUPS.iter().flat_map(|g| g.metrics.iter().copied()).collect();
    // One index lookup per metric instead of a scan over every observation.
    let rows: Vec<(String, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT m, (SELECT max(observed_on) FROM projects_macroobservation WHERE metric = m) FROM UNNEST($1::text[]) AS t(m)",
    )
    .bind(&metrics)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().filter_map(|(m, d)| Some((m, d?))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::{
        rates::{FOREIGN_SERIES, RATE_SERIES},
        scheduler, stock_index,
        us_feeds::MARKET_FEEDS,
    };
    use crate::world;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn normal_schedules_are_not_late() {
        // As seen on the live hub on Tuesday 2026-12-22, and the hours before
        // each source's next release.
        for (metric, last, today) in [
            ("fx_usd", "2026-12-22", "2026-12-22"),
            ("fx_vnd", "2026-12-20", "2026-12-27"),
            ("ff_stocks", "2026-10-01", "2027-01-12"),
            ("mk_kospi", "2026-12-18", "2026-12-22"),
            ("ir_base", "2026-12-20", "2026-12-22"),
            ("mf_deposit", "2026-12-18", "2026-12-23"),
            ("us_t10y", "2026-12-18", "2026-12-23"),
            ("wti_oil", "2026-12-15", "2026-12-24"),
            ("us_dollar_broad", "2026-12-11", "2026-12-22"),
            ("ir_deposit", "2026-10-01", "2026-12-30"),
            ("us_pce", "2026-10-01", "2026-12-23"),
            ("reer_kr", "2026-11-01", "2027-01-22"),
            ("cot_jpy", "2026-12-21", "2027-01-04"),
            ("hpr_jp", "2026-04-01", "2027-03-25"),
            ("hhd_kr", "2026-04-01", "2027-03-15"),
        ] {
            assert!(!is_late(metric, d(last), d(today)), "{metric} {last} on {today}");
        }
        // 설날 2027: Friday's values are still the newest on Wednesday.
        assert!(!is_late("mk_kospi", d("2027-02-05"), d("2027-02-11")));
        assert_eq!(Limit::Korea(4).age(d("2027-02-05"), d("2027-02-10")), 1);
        // 2026 has no holiday table, so a long holiday must fit in the margin.
        assert!(!is_late("mk_kospi", d("2026-09-23"), d("2026-09-30")));
    }

    #[test]
    fn stuck_series_are_late() {
        assert!(is_late("mk_kospi", d("2027-03-02"), d("2027-03-10")), "6 business days");
        assert!(!is_late("mk_kospi", d("2027-03-02"), d("2027-03-09")));
        assert!(is_late("fx_vnd", d("2027-03-07"), d("2027-03-17")), "a customs week was missed");
        assert!(is_late("ff_stocks", d("2027-01-01"), d("2027-05-01")), "a month was missed");
        assert!(is_late("wti_oil", d("2027-03-02"), d("2027-03-17")), "a weekly release was missed");
        assert!(is_late("us_t10y", d("2027-03-02"), d("2027-03-11")));
        assert!(is_late("ir_deposit", d("2027-01-01"), d("2027-04-12")));
        assert!(is_late("reer_kr", d("2027-01-01"), d("2027-04-20")), "a month was missed");
        assert!(is_late("cot_jpy", d("2027-03-02"), d("2027-03-22")));
        assert!(!is_late("not_watched", d("2020-01-01"), d("2027-03-09")));
        let stocks = GROUPS.iter().find(|g| g.key == "stocks").unwrap();
        assert_eq!(stocks.describe(d("2027-03-02"), d("2027-03-10")), "마지막 값 2027-03-02, 영업일 기준 6일 지남 (허용 5일)");
    }

    #[test]
    fn groups_name_real_jobs_and_metrics() {
        let mut seen = std::collections::HashSet::new();
        let world_metrics: Vec<String> = (world::AREAS.iter().map(|a| world::reer_metric(a.code)))
            .chain(world::POLICY_AREAS.iter().filter_map(|a| world::policy_metric(a.0)))
            .chain(world::house_price_areas().map(|a| world::real_house_metric(a.code)))
            .chain(world::DEBT_AREAS.iter().map(|a| world::debt_metric(a.0)))
            .chain(world::FUTURES.iter().filter_map(|f| world::futures_metric(f.0)))
            .collect();
        for g in GROUPS {
            assert!(scheduler::info(g.job).is_some(), "{}", g.job);
            for m in g.metrics {
                assert!(seen.insert(*m), "{m} is in two groups");
                let known = stock_index::metrics().contains(m)
                    || MARKET_FEEDS.iter().any(|f| f.series().iter().any(|s| s.0 == *m))
                    || RATE_SERIES.iter().any(|s| s.metric() == *m)
                    || FOREIGN_SERIES.iter().any(|s| s.0 == *m)
                    || m.strip_prefix("fx_").is_some_and(|slug| crate::fx::currency(slug).is_some())
                    || world_metrics.contains(&m.to_string())
                    || ["mf_deposit", "mf_margin_loan", "mf_securities_loan", "mf_stock_loan", "gk_close"].contains(m);
                assert!(known, "{m} is not collected by any job");
            }
        }
        for m in crate::handlers::monitor::headline_metrics() {
            assert!(seen.contains(m), "headline metric {m} is not watched");
        }
    }
}
