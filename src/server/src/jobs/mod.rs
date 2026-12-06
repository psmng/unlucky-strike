pub mod dart;
pub mod dart_calendar;
pub mod macro_data;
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

/// GET returning the JSON object body, or a short error message.
pub async fn get_json(
    http: &reqwest::Client,
    url: &str,
    params: &[(&str, String)],
    source: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let response = http.get(url).query(params).send().await.map_err(|_| format!("{source} request failed."))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{source} returned HTTP {}.", status.as_u16()));
    }
    let value: serde_json::Value = response.json().await.map_err(|_| format!("{source} returned invalid JSON."))?;
    match value {
        serde_json::Value::Object(map) => Ok(map),
        _ => Err(format!("{source} returned an invalid response.")),
    }
}
