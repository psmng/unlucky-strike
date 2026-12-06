//! /projects/public-holidays/: 공휴일·연휴 달력 and 연차 꿀팁 for the
//! featured year (next year from December). Fixed tables, no database.

use serde_json::json;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::holidays;
use crate::util::today_kst;

pub async fn page(app: &Shared, req: Req) -> HandlerResult {
    let today = today_kst();
    let year = holidays::featured_year(today);
    let report = holidays::report(year, today);
    render(app, &req, "public-holidays.html", json!({"r": report, "year": year, "today": today.to_string()})).await
}
