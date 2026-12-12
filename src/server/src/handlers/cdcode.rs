//! CD 판본 해독기 (/projects/cd-pressing-decoder/). The tables live in
//! `crate::cdcode`; decoding runs in the browser. No external data.

use std::sync::LazyLock;

use serde_json::json;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::cdcode;

static PAGE: LazyLock<serde_json::Value> = LazyLock::new(|| {
    json!({
        "data": cdcode::data_json(),
        "mould_rows": cdcode::mould_rows(),
        "block_rows": cdcode::block_rows(),
        "sign_rows": cdcode::sign_rows(),
        "sid_start": cdcode::SID_START_YEAR,
    })
});

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    render(app, &req, "cd-pressing-decoder.html", &*PAGE).await
}
