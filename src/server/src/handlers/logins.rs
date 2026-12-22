//! Sign-in history: every attempt at /admin/login/ is kept in
//! `admin_login_event` (listed at /admin/logins/), and successes and repeated
//! failures leave a Discord notice.

use axum::http::HeaderMap;

use crate::jobs::notices;

/// This many failures within the window raise one notice, then none for an
/// hour however long the attempts go on.
const FAILURES: i64 = 5;
const WINDOW_MINUTES: i32 = 15;
const QUIET_MINUTES: i32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failed,
    /// Right password, but the account may not use the admin.
    Denied,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Success => "success",
            Outcome::Failed => "failed",
            Outcome::Denied => "denied",
        }
    }
}

/// The visitor's address. Nginx appends the address it saw to whatever
/// `X-Forwarded-For` the client sent, so only the last entry can be trusted.
pub fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .and_then(|v| v.trim().parse::<std::net::IpAddr>().ok())
        .map(|ip| ip.to_canonical().to_string())
        .unwrap_or_default()
}

/// "Chrome, Windows" for the usual browsers, else the start of the
/// User-Agent as sent (scripts name themselves there).
pub fn device(headers: &HeaderMap) -> String {
    let agent = headers.get("user-agent").map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).unwrap_or_default();
    let find = |names: &[(&str, &'static str)]| names.iter().find(|(mark, _)| agent.contains(mark)).map(|(_, name)| *name);
    // Order matters: Edge, Whale and others also say "Chrome", and Chrome
    // also says "Safari"; Android also says "Linux".
    let browser = find(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("Whale/", "Whale"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]);
    let system = find(&[
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("Macintosh", "Mac"),
        ("Linux", "Linux"),
    ]);
    match (browser, system) {
        (Some(browser), Some(system)) => format!("{browser}, {system}"),
        _ => crate::util::truncate_chars(agent.trim(), 100),
    }
}

/// Keep one attempt and queue its notice. Never fails the sign-in itself.
pub async fn record(db: &sqlx::PgPool, headers: &HeaderMap, typed: &str, outcome: Outcome) {
    if let Err(e) = store(db, &client_ip(headers), &device(headers), typed, outcome).await {
        tracing::warn!("sign-in attempt not recorded: {e}");
    }
}

async fn store(db: &sqlx::PgPool, ip: &str, device: &str, typed: &str, outcome: Outcome) -> sqlx::Result<()> {
    let known: Option<(String,)> =
        sqlx::query_as("SELECT username FROM auth_user WHERE username = $1").bind(typed).fetch_optional(db).await?;
    let username = known.map(|(name,)| name).unwrap_or_default();
    let (seen,): (bool,) =
        sqlx::query_as("SELECT EXISTS (SELECT 1 FROM admin_login_event WHERE outcome = 'success' AND username = $1 AND ip = $2)")
            .bind(&username)
            .bind(ip)
            .fetch_one(db)
            .await?;
    let (id,): (i64,) =
        sqlx::query_as("INSERT INTO admin_login_event (username, outcome, ip, device) VALUES ($1, $2, $3, $4) RETURNING id")
            .bind(&username)
            .bind(outcome.as_str())
            .bind(ip)
            .bind(device)
            .fetch_one(db)
            .await?;
    let place = format!("{}, {}", if ip.is_empty() { "주소 모름" } else { ip }, notices::plain(device, 60));
    if outcome == Outcome::Success {
        let new = if seen { "" } else { " (처음 보는 주소)" };
        let text = format!("{} 로그인, {place}{new}. 본인이 아니면 비밀번호를 바꾸세요.", notices::plain(&username, 40));
        notices::queue(db, notices::LOGIN, &text).await;
    } else {
        // The failure that crosses the limit is marked, which keeps the next
        // ones quiet.
        let raised: Option<(i64,)> = sqlx::query_as(
            "UPDATE admin_login_event SET alerted = true
              WHERE id = $1
                AND (SELECT count(*) FROM admin_login_event
                      WHERE outcome <> 'success' AND created_at > now() - make_interval(mins => $2)) >= $3
                AND NOT EXISTS (SELECT 1 FROM admin_login_event WHERE alerted AND created_at > now() - make_interval(mins => $4))
             RETURNING (SELECT count(*) FROM admin_login_event
                         WHERE outcome <> 'success' AND created_at > now() - make_interval(mins => $2))",
        )
        .bind(id)
        .bind(WINDOW_MINUTES)
        .bind(FAILURES)
        .bind(QUIET_MINUTES)
        .fetch_optional(db)
        .await?;
        if let Some((count,)) = raised {
            notices::queue(db, notices::LOGIN, &format!("⚠️ {WINDOW_MINUTES}분 동안 로그인 실패 {count}회, 마지막 시도 {place}")).await;
        }
    }
    // Separate limits: a flood of failures must not push out the successes.
    sqlx::query(
        "DELETE FROM admin_login_event
          WHERE (outcome = 'success' AND created_at < now() - interval '1 year')
             OR (outcome <> 'success' AND (created_at < now() - interval '90 days' OR id <= (
                    SELECT id FROM admin_login_event WHERE outcome <> 'success' ORDER BY id DESC OFFSET 5000 LIMIT 1)))",
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Failed attempts in the last 24 hours, for the dashboard.
pub async fn failures_today(db: &sqlx::PgPool) -> i64 {
    sqlx::query_as::<_, (i64,)>(
        "SELECT count(*) FROM admin_login_event WHERE outcome <> 'success' AND created_at > now() - interval '24 hours'",
    )
    .fetch_one(db)
    .await
    .map_or(0, |(n,)| n)
}

/// Failures in a day worth a line on the dashboard.
pub const DASHBOARD_FAILURES: i64 = FAILURES;

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(name: &'static str, values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(name, value.parse().unwrap());
        }
        headers
    }

    #[test]
    fn only_the_address_nginx_added_counts() {
        let ip = |values: &[&str]| client_ip(&headers("x-forwarded-for", values));
        assert_eq!(ip(&["203.0.113.9"]), "203.0.113.9");
        assert_eq!(ip(&["1.1.1.1, 203.0.113.9"]), "203.0.113.9");
        assert_eq!(ip(&["1.1.1.1", "203.0.113.9"]), "203.0.113.9");
        assert_eq!(ip(&["::ffff:203.0.113.9"]), "203.0.113.9");
        assert_eq!(ip(&["1.1.1.1, <script>"]), "");
        assert_eq!(ip(&[]), "");
    }

    #[test]
    fn names_the_device() {
        let device = |agent: &str| device(&headers("user-agent", &[agent]));
        let chrome = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
        assert_eq!(device(chrome), "Chrome, Windows");
        assert_eq!(device(&format!("{chrome} Edg/143.0.0.0")), "Edge, Windows");
        assert_eq!(
            device(
                "Mozilla/5.0 (iPhone; CPU iPhone OS 19_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.1 Mobile/15E148 Safari/604.1"
            ),
            "Safari, iPhone"
        );
        assert_eq!(device("python-requests/2.32"), "python-requests/2.32");
        assert_eq!(device(&"x".repeat(500)).chars().count(), 100);
    }
}
