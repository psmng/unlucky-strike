//! 사주 성격 테스트 and one page per result type (일간). The test itself runs
//! in the browser; these pages only render fixed content.

use chrono::Datelike;
use serde_json::json;

use crate::app::{AppError, HandlerResult, Req, Shared, render};
use crate::routes::reverse;
use crate::saju::{self, DAY_MASTERS, ELEMENTS, RELATIONS};
use crate::util::today_kst;

fn type_list() -> Vec<serde_json::Value> {
    DAY_MASTERS
        .iter()
        .enumerate()
        .map(|(i, d)| {
            json!({
                "slug": d.slug,
                "stem": d.stem,
                "hanja": d.hanja,
                "element": d.element,
                "nature": d.nature,
                "title": d.title,
                "tagline": d.tagline,
                "tags": d.tags,
                "strengths": d.strengths,
                "weaknesses": d.weaknesses,
                "url": reverse("saju_type", &[d.slug.to_string()]).unwrap(),
                "color": ELEMENTS[d.element].color,
                "element_name": ELEMENTS[d.element].name,
                "matches": saju::matches(i),
            })
        })
        .collect()
}

/// The year the 새해 운세 section talks about: next year from December.
fn fortune_year() -> i32 {
    let today = today_kst();
    if today.month() == 12 { today.year() + 1 } else { today.year() }
}

fn new_year(index: usize, year: i32) -> serde_json::Value {
    let (ganji, hanja) = saju::year_ganji(year);
    json!({"year": year, "ganji": ganji, "hanja": hanja, "god": saju::ten_god(index, saju::year_stem(year))})
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let data = json!({"types": type_list(), "elements": ELEMENTS, "relations": RELATIONS});
    let year = fortune_year();
    let fortunes: Vec<_> = DAY_MASTERS
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let ny = new_year(i, year);
            json!({"stem": d.stem, "hanja": d.hanja, "element_name": ELEMENTS[d.element].name, "url": reverse("saju_type", &[d.slug.to_string()]).unwrap(), "god": ny["god"]})
        })
        .collect();
    let (ganji, hanja) = saju::year_ganji(year);
    render(
        app,
        &req,
        "saju-personality-test.html",
        json!({"types": type_list(), "data": data, "fortunes": fortunes, "fortune_year": year, "fortune_ganji": ganji, "fortune_hanja": hanja}),
    )
    .await
}

pub async fn kind(app: &Shared, req: Req) -> HandlerResult {
    let (index, dm) = saju::day_master(req.route.param("kind")).ok_or(AppError::NotFound)?;
    let element = &ELEMENTS[dm.element];
    // ?m=<element> is the shared quiz result: personal headline, same content.
    let shown = req.get("m").and_then(saju::element).map(|(i, e)| {
        let relation = saju::relation(dm.element, i);
        json!({"element": e, "headline": saju::headline(dm, e), "relation": relation})
    });
    render(
        app,
        &req,
        "saju-type.html",
        json!({
            "dm": dm,
            "element": element,
            "matches": saju::matches(index),
            "shown": shown,
            "new_year": new_year(index, fortune_year()),
            "types": type_list(),
            "modes": ELEMENTS.iter().map(|e| {
                let r = saju::relation(dm.element, ELEMENTS.iter().position(|x| x.slug == e.slug).unwrap());
                json!({"headline": saju::headline(dm, e), "element": e, "relation": r})
            }).collect::<Vec<_>>(),
        }),
    )
    .await
}
