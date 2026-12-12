//! CD 판본 해독기 (/projects/cd-pressing-decoder/): reference tables for
//! reading the codes in a CD's inner ring. The decoding itself runs in the
//! browser (static/projects/js/cd-pressing-decoder.js); these tables are
//! rendered on the page and handed to the script as JSON.
//!
//! The tables are our own short compilation of facts, cross-checked between
//! public sources (IFPI's SID Code implementation guide for the code format,
//! collector notes and plant histories for the assignments). Entries that only
//! one source gave, or that sources disagree on, are marked `Low` or left out.
//! Do not bulk-import third-party code lists here.

use serde::Serialize;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    /// Two or more sources agree and the plant history fits.
    High,
    /// Sources agree but give little detail, or one detailed source.
    Mid,
    /// One source only, or a shared/unclear assignment.
    Low,
}

impl Confidence {
    pub fn label(self) -> &'static str {
        match self {
            Confidence::High => "높음",
            Confidence::Mid => "보통",
            Confidence::Low => "낮음",
        }
    }
}

/// Mould SID code prefix (the first two characters of a four-character
/// mould code identify the plant).
#[derive(Serialize, Debug)]
pub struct MouldPrefix {
    pub prefix: &'static str,
    pub plant: &'static str,
    pub place: &'static str,
    pub confidence: Confidence,
}

/// A block of numeric mastering (LBR) codes Philips handed to one operator.
#[derive(Serialize, Debug)]
pub struct MasteringBlock {
    pub from: u16,
    pub to: u16,
    pub plant: &'static str,
    pub place: &'static str,
    pub confidence: Confidence,
}

/// Single lettered mastering codes (issued after the numeric blocks).
#[derive(Serialize, Debug)]
pub struct MasteringCode {
    pub code: &'static str,
    pub plant: &'static str,
    pub place: &'static str,
    pub confidence: Confidence,
}

/// Text that plants put in the mirror band, with the years it was used.
/// `pattern` is a case-insensitive regex that works in both JavaScript and
/// the Rust `regex` crate (checked by a test).
#[derive(Serialize, Debug)]
pub struct MatrixSign {
    pub pattern: &'static str,
    pub label: &'static str,
    pub plant: &'static str,
    pub from: Option<i32>,
    pub to: Option<i32>,
    pub note: &'static str,
    pub confidence: Confidence,
}

/// GS1 company prefix range (first three digits of an EAN-13).
#[derive(Serialize, Debug)]
pub struct BarcodePrefix {
    pub from: u16,
    pub to: u16,
    pub region: &'static str,
}

/// The SID programme started in 1994; plants mostly began using it in 1995.
pub const SID_START_YEAR: i32 = 1994;

use Confidence::{High, Low, Mid};

const fn mould(prefix: &'static str, plant: &'static str, place: &'static str, confidence: Confidence) -> MouldPrefix {
    MouldPrefix { prefix, plant, place, confidence }
}

const fn block(from: u16, to: u16, plant: &'static str, place: &'static str, confidence: Confidence) -> MasteringBlock {
    MasteringBlock { from, to, plant, place, confidence }
}

const fn lcode(code: &'static str, plant: &'static str, place: &'static str, confidence: Confidence) -> MasteringCode {
    MasteringCode { code, plant, place, confidence }
}

const POLYGRAM: &str = "PolyGram 계열(PDO → PMDC → Universal M&L → EDC)";

pub static MOULD_PREFIXES: &[MouldPrefix] = &[
    mould("01", POLYGRAM, "독일 하노버(랑엔하겐)", High),
    mould("02", "PolyGram 계열(PMDC, 뒤에 Cinram)", "프랑스 루비에", High),
    mould("03", POLYGRAM, "미국 킹스마운틴", High),
    mould("04", POLYGRAM, "영국 블랙번", High),
    mould("05", "Warner(WEA·WME, 뒤에 Cinram)", "독일 알스도르프", High),
    mould("07", "Sonopress", "독일 귀터슬로", High),
    mould("08", "Sonopress", "멕시코", Mid),
    mould("09", "Sonopress", "홍콩", High),
    mould("10", "Sonopress", "미국 노스캐롤라이나", High),
    mould("11", "Sonopress", "브라질", Mid),
    mould("12", "MPO", "프랑스 아베르통", High),
    mould("13", "MPO", "스페인 마드리드", High),
    mould("14", "EMI", "영국 스윈던", High),
    mould("15", "EMI(뒤에 MediaMotion)", "네덜란드 우덴", High),
    mould("16", "EMI", "미국 잭슨빌", High),
    mould("19", "Opti.Me.S.", "이탈리아", Mid),
    mould("20", "Cinram", "멕시코", Mid),
    mould("23", "Nimbus", "영국", Mid),
    mould("24", "Nimbus", "영국·미국", Mid),
    mould("25", "EMI", "이탈리아", High),
    mould("28", "Toshiba-EMI", "일본", High),
    mould("2D", "Disctronics", "미국 텍사스", Low),
    mould("2N", "Infodisc", "대만", Low),
    mould("2U", "SRC → WEA Mfg. → Cinram", "미국 올리펀트(펜실베이니아)", High),
    mould("2V", "WEA Mfg.", "미국 캘리포니아", Mid),
    mould("29", "Princo", "대만", Low),
    mould("39", "Nippon Columbia(Denon)", "일본", Mid),
    mould("40", "JVC(빅터)", "일본", High),
    mould("41", "JVC", "미국", High),
    mould("44", "Memory-Tech", "일본", High),
    mould("45", "Sony", "일본", Low),
    mould("50", "Sony DADC", "미국(테러호트·피트먼)", Mid),
    mould("51", "Sony DADC", "미국(테러호트·피트먼)", Mid),
    mould("53", "성음(Sung Eum)", "한국", Mid),
    mould("5D", "MPO", "아일랜드", Mid),
    mould("60", "Cinram", "캐나다", High),
    mould("61", "Cinram", "캐나다·미국", Mid),
    mould("63", "Sony", "홍콩", Low),
    mould("64", "Sony", "멕시코", High),
    mould("65", "Sony", "오스트레일리아", High),
    mould("66", "Sony", "브라질", High),
    mould("67", "Sony", "캐나다", High),
    mould("6Y", "Sonopress", "남아프리카공화국", High),
    mould("72", "Sony DADC", "미국(피트먼)", Mid),
    mould("74", "Denon Digital", "미국 조지아", Low),
    mould("78", "Memory-Tech(옛 Sanyo 공장)", "일본", Low),
    mould("7Q", "Nimbus", "룩셈부르크", Low),
    mould("85", "웅진(Woongjin)", "한국", Mid),
    mould("87", "Disctronics → Sony DADC UK", "영국 사우스워터", Mid),
    mould("92", "Sanyo-Verbatim", "미국", Low),
    mould("93", "Avex", "일본", Low),
    mould("94", "Sony DADC", "오스트리아 잘츠부르크", High),
    mould("97", "Optimal Media", "독일 뢰벨", High),
    mould("98", "SKC", "한국 천안", Mid),
    mould("9A", "Fuji Magne-Disk", "일본", Low),
    mould("1C", "U-Tech Media", "대만", Low),
    mould("D9", "제일음반(Jeil)", "한국", Low),
    mould("LU", "Sonopress", "싱가포르", Mid),
    mould("RV", "Sonopress", "프랑스", Mid),
];

pub static MASTERING_BLOCKS: &[MasteringBlock] = &[
    block(1, 10, POLYGRAM, "독일·프랑스·영국·미국 공장 공용", High),
    block(11, 20, "Warner(WEA·WME)", "독일 알스도르프", High),
    block(21, 30, "Sonopress", "독일과 해외 공장 공용", High),
    block(31, 40, "MPO", "프랑스·스페인", High),
    block(41, 50, "EMI", "영국 스윈던·네덜란드 우덴·미국", High),
    block(121, 130, "Nimbus", "영국·미국", Mid),
    block(151, 170, "Toshiba-EMI", "일본", Mid),
    block(221, 230, "Nippon Columbia(Denon)", "일본", Mid),
    block(231, 250, "JVC(빅터)", "일본·미국", Mid),
    block(261, 270, "Memory-Tech", "일본", Mid),
    block(321, 350, "Sony DADC", "미국(테러호트·피트먼 등)", Mid),
    block(351, 360, "DOCdata", "독일", Low),
    block(381, 390, "Cinram", "캐나다", Mid),
    block(421, 430, "Sony DADC", "미국(피트먼)", Mid),
    block(431, 440, "Denon Digital", "미국", Low),
    block(461, 470, "Memory-Tech(옛 Sanyo 공장)", "일본", Low),
    block(491, 500, "웅진(Woongjin)", "한국", Mid),
    block(501, 510, "Disctronics → Sony DADC UK", "영국 사우스워터", Mid),
    block(531, 540, "Sanyo-Verbatim", "미국", Low),
    block(541, 550, "Avex", "일본", Low),
    block(551, 560, "Sony DADC", "오스트리아 잘츠부르크", High),
    block(571, 580, "Optimal Media", "독일 뢰벨", Mid),
    block(581, 590, "SKC", "한국 천안", Mid),
    block(771, 780, "Matsushita", "미국", Low),
    block(791, 800, "Disctronics", "미국 텍사스", Low),
    block(901, 920, "WEA Mfg.", "미국 올리펀트·캘리포니아", Mid),
];

pub static MASTERING_CODES: &[MasteringCode] = &[
    lcode("LB30", "Sonopress", "독일", Mid),
    lcode("LB41", "Sonopress", "미국", Mid),
    lcode("LB43", "Sonopress", "독일·브라질", Mid),
    lcode("LB44", "Sonopress", "독일", Mid),
    lcode("LB45", "Sonopress", "독일", Mid),
    lcode("LB46", "Sonopress", "독일", Mid),
    lcode("LB47", "Sonopress", "독일", Mid),
    lcode("LB48", "Sonopress", "독일·미국", Mid),
    lcode("LB49", "Sonopress", "브라질", Mid),
    lcode("LB50", "Sonopress", "독일", Mid),
    lcode("LP73", "Sonopress", "독일", Mid),
    lcode("LP74", "Sonopress", "멕시코", Low),
    lcode("LQ23", "Sonopress", "홍콩", Low),
    lcode("LQ35", "Sonopress", "홍콩", Low),
    lcode("LW75", "Sonopress", "브라질", Low),
    lcode("LV26", "EDC", "독일 하노버", Mid),
    lcode("LV27", "EDC", "독일 하노버", Mid),
    lcode("LV88", "MPO", "프랑스", Mid),
    lcode("LY88", "MPO", "프랑스", Mid),
    lcode("LY33", "Sony DADC UK", "영국", Low),
    lcode("LY34", "Sony DADC UK", "영국", Low),
];

const fn sign(
    pattern: &'static str,
    label: &'static str,
    plant: &'static str,
    from: Option<i32>,
    to: Option<i32>,
    note: &'static str,
    confidence: Confidence,
) -> MatrixSign {
    MatrixSign { pattern, label, plant, from, to, note, confidence }
}

/// Checked in order; more specific patterns first. Every match is reported.
pub static MATRIX_SIGNS: &[MatrixSign] = &[
    sign(
        r"MADE IN W\.? ?GERMANY BY PDO",
        "MADE IN W. GERMANY BY PDO",
        "PDO(Philips-DuPont Optical), 독일 하노버",
        Some(1986),
        Some(1990),
        "통일(1990년 10월) 전 서독 시절 문구입니다.",
        High,
    ),
    sign(
        r"MADE IN GERMANY BY PDO",
        "MADE IN GERMANY BY PDO",
        "PDO, 독일 하노버",
        Some(1990),
        Some(1991),
        "통일 직후부터 PolyGram이 공장을 되찾은 1991년 8월까지 짧게 쓰였습니다.",
        High,
    ),
    sign(
        r"MADE IN GERMANY BY PMDC",
        "MADE IN GERMANY BY PMDC",
        "PMDC(PolyGram), 독일 하노버",
        Some(1993),
        Some(1999),
        "PMDC 이름은 1993년 1월부터 1999년 3월까지 쓰였습니다.",
        High,
    ),
    sign(
        r"\bPMDC\b",
        "PMDC",
        "PMDC(PolyGram 제조 법인)",
        Some(1993),
        Some(1999),
        "PolyGram 공장(독일·영국·프랑스·미국)이 PMDC 이름을 쓰던 시기입니다.",
        Mid,
    ),
    sign(
        r"\bBY PDO\b|\bPDO\b",
        "PDO",
        "PDO(Philips-DuPont Optical)",
        Some(1986),
        Some(1993),
        "Philips와 DuPont의 합작 공장 이름입니다. 독일·영국 공장이 1980년대 후반~1990년대 초에 썼습니다.",
        Mid,
    ),
    sign(
        r"UNIVERSAL M ?& ?L",
        "UNIVERSAL M&L",
        "Universal M&L(옛 PolyGram 공장)",
        Some(1999),
        None,
        "1999년 4월 PMDC가 Universal Manufacturing & Logistics로 바뀌었습니다.",
        Mid,
    ),
    sign(
        r"MANUFACTURED BY DADC AUSTRIA",
        "MANUFACTURED BY DADC AUSTRIA",
        "DADC, 오스트리아 잘츠부르크",
        Some(1987),
        Some(1988),
        "공장 가동 초기 문구입니다.",
        High,
    ),
    sign(
        r"MASTERED BY DADC AUSTRIA",
        "MASTERED BY DADC AUSTRIA",
        "DADC, 오스트리아 잘츠부르크",
        Some(1988),
        Some(1993),
        "1988년 중반부터 1993년 중반까지 쓰인 문구입니다.",
        High,
    ),
    sign(
        r"DADC AUSTRIA",
        "DADC AUSTRIA",
        "DADC, 오스트리아 잘츠부르크",
        Some(1987),
        Some(2000),
        "2000년부터는 Sony DADC 표기로 바뀌었습니다.",
        High,
    ),
    sign(r"SONY ?DADC", "SONY DADC", "Sony DADC", Some(1993), None, "Sony DADC 이름은 1990년대 중반 이후에 널리 쓰였습니다.", Mid),
    sign(
        r"\bDID[PCX]\b",
        "DIDP·DIDX·DIDC",
        "CBS/Sony·DADC 계열 사내 번호",
        Some(1983),
        None,
        "일본 CBS/Sony가 1983년에 쓰기 시작해 미국 DADC(테러호트)가 이어 쓴 번호 체계입니다.",
        Mid,
    ),
    sign(
        r"WEA MFG\.? ?OLYPHANT",
        "WEA MFG. OLYPHANT",
        "WEA Mfg., 미국 올리펀트",
        Some(1996),
        Some(2003),
        "글래스 마스터를 이 공장에서 만들었다는 뜻입니다(프레스는 다른 곳일 수 있음).",
        High,
    ),
    sign(
        r"\bSRC\b",
        "SRC",
        "Specialty Records Corporation, 미국 올리펀트",
        Some(1986),
        Some(1996),
        "1996년 말 WEA Mfg.로 이름이 바뀌기 전 표기입니다.",
        High,
    ),
    sign(
        r"EMI SWINDON",
        "EMI SWINDON",
        "EMI, 영국 스윈던",
        Some(1986),
        Some(2002),
        "1986년 5월 CD 생산을 시작해 2002년 5월 문을 닫았습니다. 글래스 마스터를 여기서 만든 표시입니다.",
        High,
    ),
    sign(r"EMI UDEN", "EMI UDEN", "EMI, 네덜란드 우덴", None, None, "", Mid),
    sign(r"NIMBUS ENGLAND", "NIMBUS ENGLAND", "Nimbus, 영국", Some(1984), Some(1986), "영국 최초 CD 공장의 초기 문구입니다.", High),
    sign(r"MASTERED BY NIMBUS", "MASTERED BY NIMBUS", "Nimbus, 영국", Some(1986), None, "", High),
    sign(r"SONOPRESS", "SONOPRESS", "Sonopress(Bertelsmann)", None, None, "", Mid),
    sign(r"\bCINRAM\b", "CINRAM", "Cinram", None, None, "캐나다 회사로 2000년대에 WEA·PolyGram 공장 여러 곳을 인수했습니다.", Mid),
    sign(r"OPTIMAL ?MEDIA", "OPTIMAL MEDIA", "Optimal Media, 독일 뢰벨", None, None, "", Mid),
    sign(r"DISCTRONICS", "DISCTRONICS", "Disctronics(영국·미국·오스트레일리아)", None, None, "", Mid),
    sign(r"\bDOCDATA\b", "DOCDATA", "DOCdata(네덜란드·독일 등)", None, None, "", Mid),
    sign(r"\bMPO\b", "MPO", "MPO, 프랑스", None, None, "", Mid),
    sign(r"\bJVC\b", "JVC", "JVC(빅터), 일본", None, None, "", Mid),
    sign(r"\bDENON\b|NIPPON COLUMBIA", "DENON", "Nippon Columbia(Denon), 일본", None, None, "", Mid),
    sign(r"TOSHIBA", "TOSHIBA", "Toshiba-EMI, 일본", None, None, "", Mid),
    sign(r"\bSKC\b", "SKC", "SKC, 한국", None, None, "1990년대 국내 CD 생산을 오래 이끈 회사입니다.", Mid),
    sign(
        r"\bW\.? ?GERMANY\b|WEST ?GERMANY",
        "W. GERMANY",
        "서독 표기",
        None,
        Some(1991),
        "나라 이름이 서독이던 때의 문구입니다. 통일(1990년 10월) 뒤 1991년 무렵까지 남은 금형도 있습니다.",
        High,
    ),
    sign(r"U\.?S\.?S\.?R\.?\b", "USSR", "소련 표기", None, Some(1991), "소련은 1991년 12월에 해체됐습니다.", High),
];

/// Common GS1 prefixes. The prefix shows where the company that owns the
/// barcode registered, not where the disc was pressed.
pub static BARCODE_PREFIXES: &[BarcodePrefix] = &[
    BarcodePrefix { from: 0, to: 19, region: "미국·캐나다" },
    BarcodePrefix { from: 30, to: 39, region: "미국" },
    BarcodePrefix { from: 60, to: 139, region: "미국·캐나다" },
    BarcodePrefix { from: 200, to: 299, region: "매장 내부용 번호" },
    BarcodePrefix { from: 300, to: 379, region: "프랑스" },
    BarcodePrefix { from: 380, to: 380, region: "불가리아" },
    BarcodePrefix { from: 400, to: 440, region: "독일" },
    BarcodePrefix { from: 450, to: 459, region: "일본" },
    BarcodePrefix { from: 460, to: 469, region: "러시아" },
    BarcodePrefix { from: 471, to: 471, region: "대만" },
    BarcodePrefix { from: 480, to: 480, region: "필리핀" },
    BarcodePrefix { from: 489, to: 489, region: "홍콩" },
    BarcodePrefix { from: 490, to: 499, region: "일본" },
    BarcodePrefix { from: 500, to: 509, region: "영국" },
    BarcodePrefix { from: 520, to: 521, region: "그리스" },
    BarcodePrefix { from: 540, to: 549, region: "벨기에·룩셈부르크" },
    BarcodePrefix { from: 560, to: 560, region: "포르투갈" },
    BarcodePrefix { from: 570, to: 579, region: "덴마크" },
    BarcodePrefix { from: 590, to: 590, region: "폴란드" },
    BarcodePrefix { from: 599, to: 599, region: "헝가리" },
    BarcodePrefix { from: 600, to: 601, region: "남아프리카공화국" },
    BarcodePrefix { from: 640, to: 649, region: "핀란드" },
    BarcodePrefix { from: 690, to: 699, region: "중국" },
    BarcodePrefix { from: 700, to: 709, region: "노르웨이" },
    BarcodePrefix { from: 729, to: 729, region: "이스라엘" },
    BarcodePrefix { from: 730, to: 739, region: "스웨덴" },
    BarcodePrefix { from: 750, to: 750, region: "멕시코" },
    BarcodePrefix { from: 760, to: 769, region: "스위스" },
    BarcodePrefix { from: 779, to: 779, region: "아르헨티나" },
    BarcodePrefix { from: 789, to: 790, region: "브라질" },
    BarcodePrefix { from: 800, to: 839, region: "이탈리아" },
    BarcodePrefix { from: 840, to: 849, region: "스페인" },
    BarcodePrefix { from: 859, to: 859, region: "체코" },
    BarcodePrefix { from: 869, to: 869, region: "튀르키예" },
    BarcodePrefix { from: 870, to: 879, region: "네덜란드" },
    BarcodePrefix { from: 880, to: 880, region: "한국" },
    BarcodePrefix { from: 885, to: 885, region: "태국" },
    BarcodePrefix { from: 888, to: 888, region: "싱가포르" },
    BarcodePrefix { from: 890, to: 890, region: "인도" },
    BarcodePrefix { from: 893, to: 893, region: "베트남" },
    BarcodePrefix { from: 899, to: 899, region: "인도네시아" },
    BarcodePrefix { from: 900, to: 919, region: "오스트리아" },
    BarcodePrefix { from: 930, to: 939, region: "오스트레일리아" },
    BarcodePrefix { from: 940, to: 949, region: "뉴질랜드" },
    BarcodePrefix { from: 955, to: 955, region: "말레이시아" },
    BarcodePrefix { from: 977, to: 977, region: "정기간행물(ISSN)" },
    BarcodePrefix { from: 978, to: 979, region: "도서(ISBN)" },
];

/// Everything the browser script needs, in one JSON object.
pub fn data_json() -> serde_json::Value {
    serde_json::json!({
        "sidStart": SID_START_YEAR,
        "mould": MOULD_PREFIXES,
        "blocks": MASTERING_BLOCKS,
        "lcodes": MASTERING_CODES,
        "signs": MATRIX_SIGNS,
        "barcodes": BARCODE_PREFIXES,
    })
}

/// Mould prefixes for the reference table on the page, grouped by country
/// order of interest for Korean collectors (Korea, Japan, then the rest).
pub fn mould_rows() -> Vec<serde_json::Value> {
    let rank = |place: &str| {
        if place.starts_with("한국") {
            0
        } else if place.starts_with("일본") {
            1
        } else {
            2
        }
    };
    let mut rows: Vec<&MouldPrefix> = MOULD_PREFIXES.iter().collect();
    rows.sort_by(|a, b| rank(a.place).cmp(&rank(b.place)).then(a.prefix.cmp(b.prefix)));
    rows.into_iter()
        .map(|m| {
            serde_json::json!({
                "prefix": m.prefix, "plant": m.plant, "place": m.place,
                "confidence": m.confidence, "confidence_label": m.confidence.label(),
            })
        })
        .collect()
}

pub fn block_rows() -> Vec<serde_json::Value> {
    MASTERING_BLOCKS
        .iter()
        .map(|b| {
            serde_json::json!({
                "range": format!("L{:03}~L{:03}", b.from, b.to), "plant": b.plant, "place": b.place,
                "confidence": b.confidence, "confidence_label": b.confidence.label(),
            })
        })
        .collect()
}

pub fn sign_rows() -> Vec<serde_json::Value> {
    MATRIX_SIGNS
        .iter()
        .filter(|s| s.from.is_some() || s.to.is_some())
        .map(|s| {
            let years = match (s.from, s.to) {
                (Some(a), Some(b)) => format!("{a}~{b}년"),
                (Some(a), None) => format!("{a}년~"),
                (None, Some(b)) => format!("~{b}년"),
                (None, None) => String::new(),
            };
            serde_json::json!({"label": s.label, "plant": s.plant, "years": years, "note": s.note})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Plant prefixes are 0-9 and A-Z (the I, O, S, Q exclusion only covers
    /// the two mould digits a plant assigns itself).
    fn sid_char(c: char) -> bool {
        c.is_ascii_digit() || c.is_ascii_uppercase()
    }

    #[test]
    fn mould_prefixes_are_unique_and_valid() {
        let mut seen = HashSet::new();
        for m in MOULD_PREFIXES {
            assert_eq!(m.prefix.len(), 2, "{}", m.prefix);
            assert!(m.prefix.chars().all(sid_char), "{}", m.prefix);
            assert!(seen.insert(m.prefix), "duplicate {}", m.prefix);
        }
    }

    #[test]
    fn mastering_blocks_do_not_overlap() {
        let mut blocks: Vec<&MasteringBlock> = MASTERING_BLOCKS.iter().collect();
        blocks.sort_by_key(|b| b.from);
        for b in &blocks {
            assert!(b.from >= 1 && b.from <= b.to && b.to <= 999, "{}-{}", b.from, b.to);
        }
        for w in blocks.windows(2) {
            assert!(w[0].to < w[1].from, "L{} overlaps L{}", w[0].to, w[1].from);
        }
    }

    #[test]
    fn lettered_mastering_codes_are_unique() {
        let mut seen = HashSet::new();
        for c in MASTERING_CODES {
            assert!(c.code.starts_with('L') && c.code.len() == 4, "{}", c.code);
            assert!(c.code.chars().any(|ch| ch.is_ascii_uppercase() && ch != 'L'), "{} must be lettered", c.code);
            assert!(seen.insert(c.code), "duplicate {}", c.code);
        }
    }

    #[test]
    fn matrix_patterns_compile_and_years_are_ordered() {
        for s in MATRIX_SIGNS {
            let re = regex::RegexBuilder::new(s.pattern).case_insensitive(true).build().unwrap();
            assert!(re.is_match(s.label), "{} should match its label", s.pattern);
            if let (Some(a), Some(b)) = (s.from, s.to) {
                assert!(a <= b, "{}", s.label);
            }
        }
    }

    #[test]
    fn matrix_patterns_do_not_cross_match() {
        let find = |text: &str| -> Vec<&str> {
            MATRIX_SIGNS
                .iter()
                .filter(|s| regex::RegexBuilder::new(s.pattern).case_insensitive(true).build().unwrap().is_match(text))
                .map(|s| s.label)
                .collect()
        };
        let west = find("MADE IN W. GERMANY BY PDO 817 123-2 02");
        assert!(west.contains(&"MADE IN W. GERMANY BY PDO") && !west.contains(&"MADE IN GERMANY BY PDO"));
        assert!(find("made in germany by pdo").contains(&"MADE IN GERMANY BY PDO"));
        assert!(!find("WEA MFG. OLYPHANT X1234 1-1-1").contains(&"SRC"));
        assert!(find("SRC 01 M1S1").contains(&"SRC"));
        assert!(find("DIDP 070123").contains(&"DIDP·DIDX·DIDC"));
        assert!(find("UNIVERSAL M & L").contains(&"UNIVERSAL M&L"));
    }

    #[test]
    fn barcode_prefixes_are_ordered() {
        for w in BARCODE_PREFIXES.windows(2) {
            assert!(w[0].from <= w[0].to && w[0].to < w[1].from, "{}", w[1].from);
        }
        assert!(BARCODE_PREFIXES.iter().any(|b| b.from == 880 && b.region == "한국"));
    }

    #[test]
    fn data_json_has_every_table() {
        let data = data_json();
        for key in ["mould", "blocks", "lcodes", "signs", "barcodes"] {
            assert!(data[key].as_array().is_some_and(|a| !a.is_empty()), "{key}");
        }
        assert_eq!(data["mould"][0]["confidence"], "high");
    }
}
