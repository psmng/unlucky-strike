//! Discord notices about the admin side: new comments and sign-ins.
//!
//! The web process never calls Discord while a visitor waits. It leaves a
//! row in `admin_notice` ([`queue`]); the scheduler collects what is waiting
//! into one message ([`send_pending`]) and deletes the rows once sent.

use std::time::Duration;

use crate::config::Config;
use crate::util::truncate_chars;

pub const LOGIN: &str = "login";
pub const COMMENT: &str = "comment";
pub const GALLERY: &str = "gallery";

/// (kind, heading, admin page) in the order they appear in a message, so
/// sign-ins stay on top however many comments arrive.
const SECTIONS: [(&str, &str, &str); 3] = [
    (LOGIN, "🔑 관리자 로그인", "/admin/logins/"),
    (COMMENT, "💬 새 블로그 댓글", "/admin/comments/"),
    (GALLERY, "🖼️ 새 갤러리 댓글", "/admin/gallery-comments/"),
];

const POLL: Duration = Duration::from_secs(10);
/// Pause after a message, so a flood of comments is one message a minute.
const AFTER_SENT: Duration = Duration::from_secs(60);
const AFTER_FAILURE: Duration = Duration::from_secs(5 * 60);
const KEEP_DAYS: i32 = 3;
/// Characters of a message left for the lines (Discord allows 2000 in all).
const LINES_BUDGET: usize = 1500;
const MAX_LINES: usize = 10;

/// Leave a notice for the scheduler. A failure is only logged: it must not
/// fail the comment or the sign-in it is about.
pub async fn queue(db: &sqlx::PgPool, kind: &str, text: &str) {
    if let Err(e) = sqlx::query("INSERT INTO admin_notice (kind, text) VALUES ($1, $2)").bind(kind).bind(text).execute(db).await {
        tracing::warn!("{kind} notice not stored: {e}");
    }
}

/// Visitor text for one line of a message: no line breaks, at most `n`
/// characters, and Discord markup shown as typed.
pub fn plain(text: &str, n: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for c in truncate_chars(&line, n).chars() {
        if "\\*_~`|[]()<>#".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Notice line of a new comment: who, what and under which post.
pub fn comment_line(author: &str, body: &str, post: &str) -> String {
    format!("{}: {} (글: {})", plain(author, 30), plain(body, 100), plain(post, 40))
}

/// One message for all waiting notices, `(kind, text)` oldest first. What
/// does not fit is only counted; the admin pages have the full lists.
pub fn message(site_url: &str, notices: &[(String, String)]) -> String {
    let sections: Vec<(&str, &str, Vec<&str>)> = SECTIONS
        .iter()
        .map(|(kind, heading, page)| (*heading, *page, notices.iter().filter(|(k, _)| k == kind).map(|(_, t)| t.as_str()).collect()))
        .filter(|(_, _, lines): &(_, _, Vec<&str>)| !lines.is_empty())
        .collect();
    let budget = LINES_BUDGET / sections.len().max(1);
    let mut out = format!("**[{} 관리]**", super::monitor::site_host(site_url));
    for (heading, page, lines) in sections {
        out.push_str(&format!("\n{heading} {}건", lines.len()));
        let (mut used, mut shown) = (0, 0);
        for line in lines.iter().take(MAX_LINES) {
            let line = truncate_chars(line, budget);
            used += line.chars().count();
            if used > budget {
                break;
            }
            out.push_str(&format!("\n- {line}"));
            shown += 1;
        }
        if shown < lines.len() {
            out.push_str(&format!("\n- 외 {}건", lines.len() - shown));
        }
        out.push_str(&format!("\n{site_url}{page}"));
    }
    out
}

/// Post everything that is waiting as one message. Ok(false): nothing to
/// send. Rows stay in place unless Discord accepted the message.
pub async fn send_pending(db: &sqlx::PgPool, http: &reqwest::Client, webhook: &str, site_url: &str) -> anyhow::Result<bool> {
    sqlx::query("DELETE FROM admin_notice WHERE created_at < now() - make_interval(days => $1)").bind(KEEP_DAYS).execute(db).await?;
    if webhook.is_empty() {
        return Ok(false);
    }
    let rows: Vec<(i64, String, String)> = sqlx::query_as("SELECT id, kind, text FROM admin_notice ORDER BY id").fetch_all(db).await?;
    if rows.is_empty() {
        return Ok(false);
    }
    let (ids, notices): (Vec<i64>, Vec<(String, String)>) = rows.into_iter().map(|(id, kind, text)| (id, (kind, text))).unzip();
    super::alerts::send(http, webhook, &message(site_url, &notices)).await.map_err(anyhow::Error::msg)?;
    sqlx::query("DELETE FROM admin_notice WHERE id = ANY($1)").bind(&ids).execute(db).await?;
    Ok(true)
}

/// Scheduler loop: look for new notices every 10 seconds.
pub async fn send_forever(db: sqlx::PgPool, http: reqwest::Client, config: std::sync::Arc<Config>) {
    let mut pause = POLL;
    loop {
        tokio::time::sleep(pause).await;
        let sending = send_pending(&db, &http, &config.server_alert_webhook_url, &config.site_url);
        pause = match tokio::time::timeout(super::monitor::DB_TIMEOUT, sending).await {
            Ok(Ok(false)) => POLL,
            Ok(Ok(true)) => AFTER_SENT,
            Ok(Err(e)) => {
                tracing::warn!("admin notices not sent: {e:#}");
                AFTER_FAILURE
            }
            Err(_) => AFTER_FAILURE,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://unluckystrike.com";

    fn notice(kind: &str, text: &str) -> (String, String) {
        (kind.into(), text.into())
    }

    #[test]
    fn visitor_text_is_one_plain_line() {
        assert_eq!(plain("a\n\n b\t[x](http://y) **@everyone**", 100), "a b \\[x\\]\\(http://y\\) \\*\\*@everyone\\*\\*");
        assert_eq!(plain("가나다라마", 3), "가나…");
    }

    #[test]
    fn sign_ins_come_first() {
        let text = message(SITE, &[notice(COMMENT, "홍길동: 안녕 (글: 제목)"), notice(LOGIN, "로그인 성공")]);
        let want = "**[unluckystrike.com 관리]**\n🔑 관리자 로그인 1건\n- 로그인 성공\nhttps://unluckystrike.com/admin/logins/\n\
                    💬 새 블로그 댓글 1건\n- 홍길동: 안녕 (글: 제목)\nhttps://unluckystrike.com/admin/comments/";
        assert_eq!(text, want);
    }

    #[test]
    fn a_flood_fits_one_message() {
        let long = comment_line(&"*".repeat(60), &"*".repeat(5000), &"*".repeat(200));
        for kinds in [&[COMMENT][..], &[LOGIN, COMMENT, GALLERY]] {
            let notices: Vec<_> = kinds.iter().flat_map(|k| (0..500).map(|_| notice(k, &long))).collect();
            let text = message(SITE, &notices);
            assert!(text.chars().count() < 1950, "{}", text.chars().count());
            assert_eq!(text.matches("500건").count(), kinds.len());
            assert_eq!(text.matches("- 외 49").count(), kinds.len(), "{text}");
        }
        let short: Vec<_> = (0..12).map(|i| notice(COMMENT, &i.to_string())).collect();
        assert!(message(SITE, &short).contains("- 9\n- 외 2건\n"));
    }
}
