//! Facts read from the text of an OpenDART filing: the price range and final
//! price of an offering (증권신고서) and how it went (증권발행실적보고서).
//! OpenDART's structured API has neither: it stops at the last filing made
//! before the price is set. Every figure is cross-checked against another one
//! in the same table, and a filing that does not add up gives nothing.

use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

use chrono::NaiveDate;
use regex::Regex;
use serde_json::{Value, json};

use super::{RETRY, request_bytes};

/// Longest filing text read. A full 증권신고서 is about 5 MB.
const MAX_TEXT: u64 = 40 * 1024 * 1024;

static CELL_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<(/?)(tr|td|th|te|tu)\b[^>]*>").unwrap());
static ANY_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static PRICE_RANGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:희망\s*공모\s*가액|공모\s*희망\s*가액)[^0-9]{0,30}([\d,]{3,})\s*원?\s*[~∼～〜-]\s*([\d,]{3,})\s*원").unwrap()
});
static LISTING_DAY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"상장일[^0-9]{0,30}(\d{4})\s*[년.]\s*(\d{1,2})\s*[월.]\s*(\d{1,2})").unwrap());

/// The main text of filing `receipt_no`. `url` is OpenDART's document.xml.
pub async fn fetch(http: &reqwest::Client, url: &str, api_key: &str, receipt_no: &str) -> Result<String, String> {
    let params = [("crtfc_key", api_key), ("rcept_no", receipt_no)];
    let build = || http.get(url).query(&params).timeout(Duration::from_secs(60));
    let body = request_bytes(build, "OpenDART", RETRY).await?;
    unpack(&body, receipt_no)
}

/// The filing in OpenDART's zip. Attachments sit beside it as
/// `<receipt>_<number>.xml`. An error answer is plain XML with a status.
fn unpack(body: &[u8], receipt_no: &str) -> Result<String, String> {
    if !body.starts_with(b"PK") {
        return Err("OpenDART did not return the filing.".into());
    }
    let broken = |_: zip::result::ZipError| "OpenDART returned a broken filing archive.".to_string();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(body)).map_err(broken)?;
    let main = archive.index_for_name(&format!("{receipt_no}.xml")).unwrap_or(0);
    let mut bytes = Vec::new();
    archive.by_index(main).map_err(broken)?.take(MAX_TEXT).read_to_end(&mut bytes).map_err(|e| broken(e.into()))?;
    // Older filings are in EUC-KR.
    Ok(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => encoding_rs::EUC_KR.decode(e.as_bytes()).0.into_owned(),
    })
}

/// Text without tags, entities and repeated spaces.
fn plain(markup: &str) -> String {
    let text = ANY_TAG.replace_all(markup, " ").replace("&cr;", " ");
    html_escape::decode_html_entities(&text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every table row of the filing as its cells. DART writes data cells as TE
/// and TU beside TD and TH.
fn table_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut open: Option<usize> = None;
    for tag in CELL_TAG.captures_iter(text) {
        let whole = tag.get(0).unwrap();
        if let (Some(start), Some(row)) = (open.take(), rows.last_mut()) {
            row.push(plain(&text[start..whole.start()]));
        }
        if &tag[1] == "/" {
            continue;
        }
        if tag[2].eq_ignore_ascii_case("tr") {
            rows.push(Vec::new());
        } else {
            open = Some(whole.end());
        }
    }
    rows
}

/// "12,000,000,000" -> 12000000000, also with its unit ("17,500원", "2,478,000주").
/// Anything but a whole number is None.
fn whole(text: &str) -> Option<i64> {
    let text = text.trim().trim_end_matches(['원', '주']);
    let digits: String = text.chars().filter(|c| *c != ',' && !c.is_whitespace()).collect();
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().ok()).flatten()
}

fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

/// Price, shares and total of the offering from the last "증권의 종류" table.
/// A correction carries the old table first and the corrected one after it.
/// `low` is the bottom of the price range where it is known: the range is
/// taken only if it starts there, since a filing also quotes the ranges of
/// other companies and of its own earlier versions.
pub fn parse_terms(text: &str, low: Option<i64>) -> Option<Value> {
    let rows = table_rows(text);
    let (header, header_row) = rows.iter().enumerate().rev().find(|(_, row)| {
        let names: Vec<String> = row.iter().map(|c| squeezed(c)).collect();
        ["증권수량", "모집(매출)가액", "모집(매출)총액"].iter().all(|want| names.iter().any(|n| n == want))
    })?;
    let cells = rows.get(header + 1)?;
    let cell = |name: &str| whole(cells.get(header_row.iter().position(|c| squeezed(c) == name)?)?);
    let (count, price, total) = (cell("증권수량")?, cell("모집(매출)가액")?, cell("모집(매출)총액")?);
    if price <= 0 || count <= 0 || price.checked_mul(count) != Some(total) {
        return None;
    }
    let low = low.unwrap_or(price);
    let band = PRICE_RANGE
        .captures_iter(&plain(text))
        .filter_map(|c| Some((whole(&c[1])?, whole(&c[2])?)))
        .filter(|(from, to)| *from == low && from < to)
        .last();
    Some(json!({ "price": price, "count": count, "total": total, "band": band.map(|(from, to)| [from, to]) }))
}

/// How the public subscription went, from a 증권발행실적보고서: the
/// "청약 및 배정현황" row of the general public, the lock-up table and the
/// listing day.
pub fn parse_result(text: &str) -> Option<Value> {
    let rows = table_rows(text);
    // Name, then offered (shares, %), subscribed and allotted (cases, shares, won, %).
    let public = rows.iter().find(|row| {
        let name = squeezed(row.first().map(String::as_str).unwrap_or(""));
        row.len() == 11 && (name.starts_with("일반투자자") || name.starts_with("일반청약자"))
    })?;
    let (offered, cases, subscribed) = (whole(&public[1])?, whole(&public[3])?, whole(&public[4])?);
    let (allotted, paid) = (whole(&public[8])?, whole(&public[9])?);
    if offered <= 0 || allotted <= 0 || paid % allotted != 0 {
        return None;
    }
    // Institutions' shares without a lock-up, as a share of all they got.
    let unlocked = rows
        .iter()
        .find(|row| row.len() > 2 && squeezed(&row[0]).starts_with("미확약"))
        .and_then(|row| row.last()?.trim_end_matches('%').trim().parse::<f64>().ok())
        .filter(|p| (0.0..=100.0).contains(p));
    let listing = LISTING_DAY
        .captures(&plain(text))
        .and_then(|c| NaiveDate::from_ymd_opt(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?));
    Some(json!({
        "price": paid / allotted,
        "offered": offered,
        "cases": cases,
        "subscribed": subscribed,
        "allotted": allotted,
        "competition": (subscribed as f64 / offered as f64 * 100.0).round() / 100.0,
        "lockup": unlocked.map(|p| ((100.0 - p) * 100.0).round() / 100.0),
        "listing": listing.map(|d| d.to_string()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// 데스틴파워's filings of December 2026, cut to the tables read here.
    const RESULT: &str = r#"<DOCUMENT><TABLE><THEAD><TR><TH ROWSPAN="2">구 분</TH><TH>최초 배정</TH><TH>청약 현황</TH></TR></THEAD>
        <TBODY><TR><TD>기관투자자</TD><TE>1,500,000</TE><TE>75.00</TE><TE>798</TE><TE>1,500,000</TE><TE>9,000,000,000</TE><TE>6.76</TE><TE>798</TE><TE>1,500,000</TE><TE>9,000,000,000</TE><TE>75.00</TE></TR>
        <TR ACOPY="Y"><TD><P>일반투자자</P></TD><TE>500,000</TE><TE>25.00</TE><TE>31,646</TE><TE>20,689,110</TE><TE>124,134,660,000</TE><TE>93.24</TE><TE>31,646</TE><TE>500,000</TE><TE>3,000,000,000</TE><TE>25.00</TE></TR></TBODY></TABLE>
        <TABLE><TR><TD>미확약</TD><TE>202,527</TE><TE>65.29</TE><TE>856,031</TE><TE>57.07</TE></TR></TABLE>
        <P>2. 증자 등기일&cr;2026년 12월 18일 (예정)</P><P>3. 상장일(매매개시일)&cr;2026년 12월 22일 (예정)</P></DOCUMENT>"#;
    const FINAL: &str = r#"<TABLE><TR><TH>증권의종류</TH><TH>증권수량</TH><TH>액면가액</TH><TH>모집(매출)<BR/>가액</TH><TH>모집(매출)총액</TH><TH>모집(매출)방법</TH></TR>
        <TR><TD>보통주</TD><TE>2,200,000</TE><TE>500</TE><TE>8,000</TE><TE>17,600,000,000</TE><TD>일반공모</TD></TR></TABLE>
        <P>비교회사의 희망공모가액 9,000원 ~ 10,000원</P>
        <P>데스틴파워㈜의 제시 희망공모가액인 8,000원 ~ 11,000원 중 최저가액인 8,000원 기준입니다.</P>
        <TABLE><TR><TH>증권의종류</TH><TH>증권수량</TH><TH>액면가액</TH><TH>모집(매출)가액</TH><TH>모집(매출)총액</TH><TH>모집(매출)방법</TH></TR>
        <TR><TD>보통주</TD><TE>2,000,000</TE><TE>500</TE><TE>6,000</TE><TE>12,000,000,000</TE><TD>일반공모</TD></TR></TABLE>"#;

    #[test]
    fn reads_the_final_price_and_the_range_it_came_from() {
        let terms = parse_terms(FINAL, Some(8000)).unwrap();
        assert_eq!(terms, json!({"price": 6000, "count": 2000000, "total": 12000000000_i64, "band": [8000, 11000]}));
        assert_eq!(parse_terms(FINAL, None).unwrap()["band"], Value::Null, "no range starts at the final price");
        // Some filings repeat the table with units in the cells.
        let units = FINAL
            .replace("6,000</TE>", "6,000원</TE>")
            .replace("12,000,000,000<", "12,000,000,000원<")
            .replace("2,000,000<", "2,000,000주<");
        assert_eq!(parse_terms(&units, Some(8000)).unwrap(), terms);
        // A price that does not multiply out is not a price.
        assert_eq!(parse_terms(&FINAL.replace("12,000,000,000", "12,000,000,001"), Some(8000)), None);
        assert_eq!(parse_terms("<P>해당사항 없습니다.</P>", None), None);
    }

    #[test]
    fn reads_how_the_subscription_went() {
        let result = parse_result(RESULT).unwrap();
        assert_eq!(result["competition"], 41.38);
        assert_eq!((&result["price"], &result["cases"]), (&json!(6000), &json!(31646)));
        assert_eq!((&result["listing"], &result["lockup"]), (&json!("2026-12-22"), &json!(42.93)));
        assert_eq!(parse_result(&RESULT.replace("3,000,000,000", "-")), None);
        assert_eq!(parse_result(FINAL), None);
    }

    #[test]
    fn unpacks_the_filing_among_its_attachments() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let euc_kr = encoding_rs::EUC_KR.encode("<P>상장일</P>").0.into_owned();
        for (name, body) in [("20261216000247_00760.xml", b"<P>x</P>".to_vec()), ("20261216000247.xml", euc_kr)] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&body).unwrap();
        }
        let body = zip.finish().unwrap().into_inner();
        assert_eq!(unpack(&body, "20261216000247").unwrap(), "<P>상장일</P>");
        let error = "<?xml version=\"1.0\"?><result><status>014</status><message>파일이 존재하지 않습니다.</message></result>";
        assert!(unpack(error.as_bytes(), "20261216000247").is_err());
        assert!(unpack(b"PK\x03\x04cut", "20261216000247").is_err());
    }
}
