//! 로또 6/45 rules and the numbers behind the lotto pages: draw dates, prize
//! tax, matching a ticket against a draw, and statistics over all draws.
//! No I/O here; `jobs::lotto` fills `projects_lottodraw` and
//! `handlers::lotto` reads it.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::Serialize;

/// Round 1 was drawn on Saturday 2002-12-07; one round every Saturday since.
pub const FIRST_DRAW: NaiveDate = NaiveDate::from_ymd_opt(2002, 12, 7).unwrap();
/// Live draw on MBC at about 20:35 KST; sales close at 20:00.
pub const DRAW_TIME: NaiveTime = NaiveTime::from_hms_opt(20, 35, 0).unwrap();
pub const SALES_CLOSE: NaiveTime = NaiveTime::from_hms_opt(20, 0, 0).unwrap();
/// 1~5등 names and what each needs.
pub const RANKS: [(&str, &str); 5] =
    [("1등", "6개 번호 일치"), ("2등", "5개 + 보너스 번호 일치"), ("3등", "5개 일치"), ("4등", "4개 일치"), ("5등", "3개 일치")];
/// Fixed 4등 and 5등 prizes (원).
pub const FIXED_PRIZES: [i64; 2] = [50_000, 5_000];
/// Number ranges by official ball colour.
pub const BANDS: [(i16, i16); 5] = [(1, 10), (11, 20), (21, 30), (31, 40), (41, 45)];

pub fn draw_date(round: i32) -> NaiveDate {
    FIRST_DRAW + Duration::days(7 * (round as i64 - 1))
}

/// The latest round drawn on or before `date` (0 before round 1).
pub fn round_on(date: NaiveDate) -> i32 {
    if date < FIRST_DRAW {
        return 0;
    }
    ((date - FIRST_DRAW).num_days() / 7 + 1) as i32
}

/// The latest round whose draw has taken place at `now` (KST).
pub fn latest_drawn(now: NaiveDateTime) -> i32 {
    let round = round_on(now.date());
    if round > 0 && draw_date(round) == now.date() && now.time() < DRAW_TIME { round - 1 } else { round }
}

/// The next round to be drawn after `now` (KST), with its draw date.
pub fn next_draw(now: NaiveDateTime) -> (i32, NaiveDate) {
    let round = latest_drawn(now) + 1;
    (round, draw_date(round))
}

/// Ball colour class (1~5) of a number, as on the official balls.
pub fn band(n: i16) -> usize {
    BANDS.iter().position(|(lo, hi)| (*lo..=*hi).contains(&n)).map(|i| i + 1).unwrap_or(1)
}

/// Withholding tax on one winning game (소득세법 §129, 지방소득세 10%):
/// none up to 2,000,000 won; otherwise income tax 20% up to 300,000,000
/// won and 30% above, on the prize less the 1,000 won ticket, plus local
/// income tax of 10% of it. Same rule as lotto-number-generator.js.
pub fn tax(prize: i64) -> i64 {
    if prize <= 2_000_000 {
        return 0;
    }
    let base = prize - 1_000;
    let low = base.min(300_000_000);
    let high = (base - 300_000_000).max(0);
    let income = (low * 20 + high * 30) / 100 / 10 * 10;
    let local = income / 10 / 10 * 10;
    income + local
}

/// One stored draw.
#[derive(Clone, Debug, Serialize)]
pub struct Draw {
    pub round: i32,
    pub date: NaiveDate,
    pub numbers: [i16; 6],
    pub bonus: i16,
    /// 1~5등 winning games, once announced.
    pub winners: Option<[i64; 5]>,
    /// 1~5등 prize per game (원).
    pub prizes: Option<[i64; 5]>,
    pub total_sales: Option<i64>,
}

impl Draw {
    pub fn sum(&self) -> i32 {
        self.numbers.iter().map(|&n| n as i32).sum()
    }

    pub fn odd(&self) -> usize {
        self.numbers.iter().filter(|&&n| n % 2 == 1).count()
    }

    /// Numbers 23 and up count as high (고저).
    pub fn high(&self) -> usize {
        self.numbers.iter().filter(|&&n| n >= 23).count()
    }

    /// Pairs of consecutive numbers (e.g. 7-8).
    pub fn consecutive_pairs(&self) -> usize {
        self.numbers.windows(2).filter(|w| w[1] == w[0] + 1).count()
    }

    pub fn band_counts(&self) -> [usize; 5] {
        let mut out = [0; 5];
        for &n in &self.numbers {
            out[band(n) - 1] += 1;
        }
        out
    }

    /// 1~5 for a winning ticket, None otherwise.
    pub fn rank_of(&self, pick: &[i16]) -> Option<usize> {
        let hits = pick.iter().filter(|n| self.numbers.contains(n)).count();
        match hits {
            6 => Some(1),
            5 if pick.contains(&self.bonus) => Some(2),
            5 => Some(3),
            4 => Some(4),
            3 => Some(5),
            _ => None,
        }
    }

    pub fn matches(&self, pick: &[i16]) -> usize {
        pick.iter().filter(|n| self.numbers.contains(n)).count()
    }
}

/// Six different numbers from 1 to 45 in text such as "3, 11 23 30-41 45".
pub fn parse_pick(text: &str) -> Result<Vec<i16>, &'static str> {
    let mut out: Vec<i16> = Vec::new();
    for part in text.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()) {
        let n: i16 = part.parse().map_err(|_| "번호는 1부터 45 사이 숫자로 입력하세요.")?;
        if !(1..=45).contains(&n) {
            return Err("번호는 1부터 45 사이 숫자로 입력하세요.");
        }
        if out.contains(&n) {
            return Err("같은 번호가 두 번 들어 있습니다.");
        }
        out.push(n);
    }
    if out.len() != 6 {
        return Err("번호 6개를 입력하세요.");
    }
    out.sort_unstable();
    Ok(out)
}

/// How one number has done over a set of draws.
#[derive(Clone, Debug, Serialize)]
pub struct NumberStat {
    pub n: i16,
    pub band: usize,
    /// Times drawn as a winning number (bonus not counted).
    pub count: usize,
    pub bonus: usize,
    /// Times drawn in the recent window.
    pub recent: usize,
    /// Latest round it was drawn in (bonus not counted), and rounds since.
    pub last_round: Option<i32>,
    pub gap: Option<i32>,
}

/// Statistics over draws sorted by round (ascending).
#[derive(Clone, Debug, Serialize)]
pub struct Stats {
    pub rounds: usize,
    pub first_round: i32,
    pub last_round: i32,
    pub recent_window: usize,
    pub numbers: Vec<NumberStat>,
    /// Draws by count of odd numbers (index 0~6).
    pub odd: [usize; 7],
    /// Draws by count of high numbers (23~45).
    pub high: [usize; 7],
    /// (label, draws) by sum of the six numbers.
    pub sums: Vec<(String, usize)>,
    pub average_sum: f64,
    /// Draws with at least one consecutive pair.
    pub with_consecutive: usize,
    /// Average numbers per draw in each colour band.
    pub band_average: [f64; 5],
    /// Draws with numbers repeated from the round before (이월수), by count.
    pub repeats: [usize; 7],
}

pub const SUM_BUCKETS: [(i32, i32); 7] = [(21, 99), (100, 119), (120, 139), (140, 159), (160, 179), (180, 199), (200, 255)];

pub fn stats(draws: &[Draw], recent_window: usize) -> Stats {
    let last_round = draws.last().map(|d| d.round).unwrap_or(0);
    let recent_from = draws.len().saturating_sub(recent_window);
    let mut numbers: Vec<NumberStat> =
        (1..=45).map(|n| NumberStat { n, band: band(n), count: 0, bonus: 0, recent: 0, last_round: None, gap: None }).collect();
    let mut odd = [0; 7];
    let mut high = [0; 7];
    let mut sums = vec![0usize; SUM_BUCKETS.len()];
    let mut sum_total = 0i64;
    let mut with_consecutive = 0;
    let mut band_total = [0usize; 5];
    let mut repeats = [0; 7];
    for (i, d) in draws.iter().enumerate() {
        for &n in &d.numbers {
            let s = &mut numbers[(n - 1) as usize];
            s.count += 1;
            s.last_round = Some(d.round);
            if i >= recent_from {
                s.recent += 1;
            }
        }
        numbers[(d.bonus - 1) as usize].bonus += 1;
        odd[d.odd()] += 1;
        high[d.high()] += 1;
        let sum = d.sum();
        sum_total += sum as i64;
        if let Some(b) = SUM_BUCKETS.iter().position(|(lo, hi)| (*lo..=*hi).contains(&sum)) {
            sums[b] += 1;
        }
        if d.consecutive_pairs() > 0 {
            with_consecutive += 1;
        }
        for (t, c) in band_total.iter_mut().zip(d.band_counts()) {
            *t += c;
        }
        if i > 0 && draws[i - 1].round + 1 == d.round {
            repeats[d.matches(&draws[i - 1].numbers)] += 1;
        }
    }
    for s in &mut numbers {
        s.gap = s.last_round.map(|r| last_round - r);
    }
    let n = draws.len().max(1) as f64;
    Stats {
        rounds: draws.len(),
        first_round: draws.first().map(|d| d.round).unwrap_or(0),
        last_round,
        recent_window: draws.len().min(recent_window),
        numbers,
        odd,
        high,
        sums: SUM_BUCKETS
            .iter()
            .zip(sums)
            .map(|((lo, hi), c)| {
                let label = match (*lo, *hi) {
                    (21, h) => format!("{h} 이하"),
                    (l, 255) => format!("{l} 이상"),
                    (l, h) => format!("{l}~{h}"),
                };
                (label, c)
            })
            .collect(),
        average_sum: sum_total as f64 / n,
        with_consecutive,
        band_average: band_total.map(|t| t as f64 / n),
        repeats,
    }
}

/// How a ticket would have done in every draw.
#[derive(Clone, Debug, Serialize)]
pub struct History {
    /// Wins by rank (index 0 = 1등).
    pub wins: [usize; 5],
    /// Rounds the ticket won, newest first (at most `limit`).
    pub rounds: Vec<(i32, usize)>,
    /// Draws by matched numbers (index 0~6).
    pub matches: [usize; 7],
    pub total_prize: i64,
}

pub fn history(draws: &[Draw], pick: &[i16], limit: usize) -> History {
    let mut h = History { wins: [0; 5], rounds: Vec::new(), matches: [0; 7], total_prize: 0 };
    for d in draws.iter().rev() {
        h.matches[d.matches(pick)] += 1;
        if let Some(rank) = d.rank_of(pick) {
            h.wins[rank - 1] += 1;
            if let Some(prizes) = d.prizes {
                h.total_prize += prizes[rank - 1];
            }
            if h.rounds.len() < limit {
                h.rounds.push((d.round, rank));
            }
        }
    }
    h
}

/// "2026년 12월 12일(토)".
pub fn date_text(d: NaiveDate) -> String {
    const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
    format!("{}년 {}월 {}일({})", d.year(), d.month(), d.day(), WEEKDAYS[d.weekday().num_days_from_monday() as usize])
}

/// 1234567 -> "1,234,567".
pub fn comma(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Won amount in 억/만 units for headlines: 2,345,678,901 -> "23억 4,568만 원".
pub fn won_short(won: i64) -> String {
    if won < 10_000 {
        return format!("{}원", comma(won));
    }
    let eok = won / 100_000_000;
    let man = (won % 100_000_000 + 5_000) / 10_000;
    match (eok, man) {
        (0, 10_000) => "1억 원".to_string(),
        (0, m) => format!("{}만 원", comma(m)),
        (e, 0) => format!("{}억 원", comma(e)),
        (e, 10_000) => format!("{}억 원", comma(e + 1)),
        (e, m) => format!("{}억 {}만 원", comma(e), comma(m)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn draw(round: i32, numbers: [i16; 6], bonus: i16) -> Draw {
        Draw { round, date: draw_date(round), numbers, bonus, winners: None, prizes: None, total_sales: None }
    }

    #[test]
    fn rounds_and_dates() {
        assert_eq!(draw_date(1), FIRST_DRAW);
        assert_eq!(draw_date(1254), NaiveDate::from_ymd_opt(2026, 12, 12).unwrap());
        assert_eq!(round_on(NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()), 1254);
        assert_eq!(round_on(NaiveDate::from_ymd_opt(2002, 12, 6).unwrap()), 0);
        assert_eq!(latest_drawn(at("2026-12-19 20:34")), 1254);
        assert_eq!(latest_drawn(at("2026-12-19 20:35")), 1255);
        assert_eq!(latest_drawn(at("2026-12-20 09:00")), 1255);
        assert_eq!(next_draw(at("2026-12-18 10:00")), (1255, NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()));
        assert_eq!(date_text(draw_date(1254)), "2026년 12월 12일(토)");
    }

    #[test]
    fn prize_tax() {
        assert_eq!(tax(5_000), 0);
        assert_eq!(tax(2_000_000), 0);
        // 20억: 3억까지 22%, 나머지 33% (필요경비 1,000원).
        assert_eq!(tax(2_000_000_000), 627_000_000 - 330);
        assert_eq!(tax(1_500_000_000), 462_000_000 - 330);
        assert_eq!(tax(60_000_000), (59_999_000i64 * 20 / 100) / 10 * 10 + (59_999_000i64 * 20 / 100) / 10 / 10 * 10);
    }

    #[test]
    fn ranks() {
        let d = draw(1, [1, 2, 3, 4, 5, 6], 7);
        assert_eq!(d.rank_of(&[1, 2, 3, 4, 5, 6]), Some(1));
        assert_eq!(d.rank_of(&[1, 2, 3, 4, 5, 7]), Some(2));
        assert_eq!(d.rank_of(&[1, 2, 3, 4, 5, 8]), Some(3));
        assert_eq!(d.rank_of(&[1, 2, 3, 4, 7, 8]), Some(4));
        assert_eq!(d.rank_of(&[1, 2, 3, 7, 8, 9]), Some(5));
        assert_eq!(d.rank_of(&[1, 2, 7, 8, 9, 10]), None);
        assert_eq!((d.sum(), d.odd(), d.high(), d.consecutive_pairs()), (21, 3, 0, 5));
    }

    #[test]
    fn picks() {
        assert_eq!(parse_pick("45, 1 3-10/22,7").unwrap(), vec![1, 3, 7, 10, 22, 45]);
        assert!(parse_pick("1 2 3 4 5").is_err());
        assert!(parse_pick("1 2 3 4 5 46").is_err());
        assert!(parse_pick("1 1 3 4 5 6").is_err());
        assert!(parse_pick("0 1 3 4 5 6").is_err());
    }

    #[test]
    fn statistics_and_history() {
        let draws = vec![draw(1, [1, 2, 3, 4, 5, 6], 7), draw(2, [1, 12, 23, 34, 40, 45], 2), draw(3, [10, 11, 20, 21, 30, 31], 1)];
        let s = stats(&draws, 2);
        assert_eq!((s.rounds, s.first_round, s.last_round, s.recent_window), (3, 1, 3, 2));
        let one = &s.numbers[0];
        assert_eq!((one.count, one.bonus, one.recent, one.last_round, one.gap), (2, 1, 1, Some(2), Some(1)));
        assert_eq!(s.numbers[6].count, 0);
        assert_eq!(s.numbers[6].gap, None);
        assert_eq!(s.odd[3], 3);
        assert_eq!(s.with_consecutive, 2);
        assert_eq!(s.repeats[1], 1, "round 2 repeats 1 from round 1");
        assert_eq!(s.repeats[0], 1);
        assert_eq!(s.sums[0], ("99 이하".to_string(), 1));
        let h = history(&draws, &[1, 2, 3, 4, 5, 7], 10);
        assert_eq!(h.wins, [0, 1, 0, 0, 0]);
        assert_eq!(h.rounds, vec![(1, 2)]);
        assert_eq!((h.matches[0], h.matches[1], h.matches[5]), (1, 1, 1));
    }

    #[test]
    fn short_won() {
        assert_eq!(won_short(2_345_678_901), "23억 4,568만 원");
        assert_eq!(won_short(1_500_000), "150만 원");
        assert_eq!(won_short(5_000), "5,000원");
        assert_eq!(won_short(2_000_000_000), "20억 원");
        assert_eq!(won_short(1_999_996_000), "20억 원");
        assert_eq!(won_short(5_000), "5,000원");
        assert_eq!(comma(-1234), "-1,234");
        assert_eq!(comma(100), "100");
    }
}
