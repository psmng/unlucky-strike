pub mod alerts;
pub mod analytics;
pub mod applyhome;
pub mod apt_complex;
pub mod apt_rent;
pub mod apt_trade;
pub mod dart;
pub mod dart_calendar;
pub mod finlife;
pub mod fx;
pub mod google;
pub mod history;
pub mod indexnow;
pub mod lotto;
pub mod macro_data;
pub mod markets;
pub mod monitor;
pub mod price_index;
pub mod rates;
pub mod scheduler;

use std::time::Duration;

/// HTTP client with the old Python timeouts (3.05 s connect, 10 s read).
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_millis(3050))
        .timeout(Duration::from_secs(13))
        .user_agent("unluckystrike/1.0")
        .build()
        .expect("http client")
}

/// Error text with its causes (TLS, DNS, timeout ...) for logs. The URL is
/// dropped because API keys travel in the query string.
pub fn describe_error(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// Retries for scheduled API calls. Transient failures (connection errors,
/// timeouts, HTTP 408/429/5xx) are tried again after 2 s, 4 s, 8 s plus up to
/// 25% jitter, or after Retry-After when the server asks for longer. Other
/// 4xx answers fail at once. A job that still fails is retried hourly by the
/// scheduler, so this only rides out short upstream blips.
#[derive(Clone, Copy, Debug)]
pub struct Retry {
    /// Tries in total, the first one included.
    pub attempts: u32,
    pub base: Duration,
    /// Longest single wait; a longer Retry-After gives up instead.
    pub max_wait: Duration,
}

pub const RETRY: Retry = Retry { attempts: 4, base: Duration::from_secs(2), max_wait: Duration::from_secs(30) };

impl Retry {
    /// Wait before the next try after failed try number `attempt` (from 1),
    /// or None to give up. `jitter` is in [0, 1).
    pub fn delay(&self, attempt: u32, retry_after: Option<Duration>, jitter: f64) -> Option<Duration> {
        if attempt >= self.attempts {
            return None;
        }
        let backoff = self.base.saturating_mul(1 << (attempt - 1).min(16));
        let backoff = backoff + backoff.mul_f64(jitter.clamp(0.0, 1.0) * 0.25);
        match retry_after {
            Some(asked) if asked > self.max_wait => None,
            Some(asked) => Some(asked.max(backoff).min(self.max_wait)),
            None => Some(backoff.min(self.max_wait)),
        }
    }
}

/// HTTP statuses worth trying again: timeouts, rate limits, server errors.
pub fn transient_status(status: u16) -> bool {
    status == 408 || status == 429 || (500..600).contains(&status)
}

fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    let value = response.headers().get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    value.trim().parse::<u64>().ok().map(Duration::from_secs)
}

/// Send the request `build` makes, retrying transient failures per `policy`.
/// Returns the successful response, or a short error message for job
/// status and alerts.
pub async fn send_with_retry(
    build: impl Fn() -> reqwest::RequestBuilder,
    source: &str,
    policy: Retry,
) -> Result<reqwest::Response, String> {
    let mut attempt = 1;
    loop {
        let (message, wait_hint) = match build().send().await {
            Ok(response) if response.status().is_success() => return Ok(response),
            Ok(response) => {
                let status = response.status().as_u16();
                let message = format!("{source} returned HTTP {status}");
                if !transient_status(status) {
                    return Err(format!("{message}."));
                }
                (message, retry_after(&response))
            }
            Err(e) => {
                let permanent = e.is_builder() || e.is_redirect();
                tracing::warn!("{source} request failed: {}", describe_error(e));
                if permanent {
                    return Err(format!("{source} request failed."));
                }
                (format!("{source} request failed"), None)
            }
        };
        let Some(delay) = policy.delay(attempt, wait_hint, rand::random::<f64>()) else {
            return Err(if attempt > 1 { format!("{message} after {attempt} attempts.") } else { format!("{message}.") });
        };
        tracing::warn!("{message}; retrying in {:.1} s (attempt {}/{}).", delay.as_secs_f64(), attempt + 1, policy.attempts);
        tokio::time::sleep(delay).await;
        attempt += 1;
    }
}

/// GET returning the JSON object body, or a short error message. Transient
/// failures are retried (see `RETRY`).
pub async fn get_json(
    http: &reqwest::Client,
    url: &str,
    params: &[(&str, String)],
    source: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    get_json_with(http, url, params, source, RETRY).await
}

pub async fn get_json_with(
    http: &reqwest::Client,
    url: &str,
    params: &[(&str, String)],
    source: &str,
    policy: Retry,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let response = send_with_retry(|| http.get(url).query(params), source, policy).await?;
    let value: serde_json::Value = response.json().await.map_err(|_| format!("{source} returned invalid JSON."))?;
    match value {
        serde_json::Value::Object(map) => Ok(map),
        _ => Err(format!("{source} returned an invalid response.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn backoff_doubles_with_jitter_and_respects_retry_after() {
        let s = Duration::from_secs;
        assert_eq!(RETRY.delay(1, None, 0.0), Some(s(2)));
        assert_eq!(RETRY.delay(2, None, 0.0), Some(s(4)));
        assert_eq!(RETRY.delay(3, None, 0.0), Some(s(8)));
        assert_eq!(RETRY.delay(4, None, 0.0), None, "4 attempts in total");
        assert_eq!(RETRY.delay(1, None, 0.999).map(|d| d.as_millis()), Some(2499));
        assert_eq!(RETRY.delay(1, Some(s(10)), 0.0), Some(s(10)));
        assert_eq!(RETRY.delay(3, Some(s(1)), 0.0), Some(s(8)));
        assert_eq!(RETRY.delay(1, Some(s(30)), 0.0), Some(s(30)));
        assert_eq!(RETRY.delay(1, Some(s(3600)), 0.0), None, "a long Retry-After waits for the hourly job retry");
    }

    #[test]
    fn transient_statuses() {
        for code in [408, 429, 500, 502, 503, 504] {
            assert!(transient_status(code), "{code}");
        }
        for code in [400, 401, 403, 404, 422] {
            assert!(!transient_status(code), "{code}");
        }
    }

    /// Serve one canned response per connection, in order; the last repeats.
    async fn serve(responses: Vec<&'static str>) -> (String, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/api", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let n = counter.fetch_add(1, Ordering::SeqCst);
                let (status, body) = responses[n.min(responses.len() - 1)].split_once('|').unwrap();
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (url, hits)
    }

    const FAST: Retry = Retry { attempts: 4, base: Duration::from_millis(1), max_wait: Duration::from_millis(50) };

    #[tokio::test]
    async fn retries_transient_errors_until_success() {
        let (url, hits) = serve(vec!["502 Bad Gateway|", "503 Service Unavailable|", r#"200 OK|{"observations":[]}"#]).await;
        let map = get_json_with(&http_client(), &url, &[], "FRED", FAST).await.unwrap();
        assert!(map.contains_key("observations"));
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn gives_up_after_the_last_attempt() {
        let (url, hits) = serve(vec!["502 Bad Gateway|"]).await;
        let err = get_json_with(&http_client(), &url, &[], "FRED", FAST).await.unwrap_err();
        assert_eq!(err, "FRED returned HTTP 502 after 4 attempts.");
        assert_eq!(hits.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn client_errors_are_not_retried() {
        let (url, hits) = serve(vec![r#"400 Bad Request|{"error_code":400}"#]).await;
        let err = get_json_with(&http_client(), &url, &[], "FRED", FAST).await.unwrap_err();
        assert_eq!(err, "FRED returned HTTP 400.");
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn connection_errors_are_retried() {
        // Bind then drop a listener so the port refuses connections.
        let addr = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
        let err = get_json_with(&http_client(), &format!("http://{addr}/"), &[], "ECOS", FAST).await.unwrap_err();
        assert_eq!(err, "ECOS request failed after 4 attempts.");
    }
}
