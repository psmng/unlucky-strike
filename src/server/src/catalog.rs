//! Site-wide catalog of tool pages, grouped by category (port of main/catalog.py).
//!
//! One source of truth for the global navigation, the /tools/ hub and category
//! pages, the home portal, breadcrumbs, related-tool links, the footer and site
//! search. Adding a tool here only links it; it does not change its address.

use serde::Serialize;

use crate::routes::reverse;

pub struct Tool {
    pub url_name: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub keywords: &'static str,
    pub arg: Option<&'static str>,
    pub popular: bool,
    pub is_new: bool,
}

pub struct ToolCategory {
    pub slug: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub tools: &'static [Tool],
}

const fn tool(url_name: &'static str, title: &'static str, summary: &'static str, keywords: &'static str) -> Tool {
    Tool { url_name, title, summary, keywords, arg: None, popular: false, is_new: false }
}
const fn popular(mut t: Tool) -> Tool {
    t.popular = true;
    t
}
const fn new(mut t: Tool) -> Tool {
    t.is_new = true;
    t
}
#[allow(dead_code)] // kept for legacy /projects/<project> entries
const fn with_arg(mut t: Tool, arg: &'static str) -> Tool {
    t.arg = Some(arg);
    t
}

pub static CATEGORIES: &[ToolCategory] = &[
    ToolCategory {
        slug: "calculators",
        title: "계산기",
        description: "연봉 실수령액, 실업급여, 연말정산 환급액, 자동차세 연납, 취득세, 중개수수료, 대출 이자, 중도상환수수료, 전월세 전환, 부가세, 퇴직금, 시급·주휴수당, 적금 이자, 만 나이, 평수, 퍼센트, BMI 계산을 바로 할 수 있는 무료 계산기 모음입니다.",
        tools: &[
            popular(tool("date_calculator", "날짜 계산기", "D-day, 근속일수, 만 나이", "디데이 d-day 날짜 일수 근속 만나이 나이 기념일")),
            popular(tool("loan_calculator", "대출 이자 계산기", "월 상환금과 총 이자", "대출 이자 원리금 균등 상환 주택담보 신용대출")),
            new(tool(
                "salary_calculator",
                "연봉 실수령액 계산기",
                "4대보험·소득세 뺀 월급",
                "연봉 실수령액 월급 세후 4대보험 국민연금 건강보험 소득세 간이세액표",
            )),
            popular(tool("percentage_calculator", "퍼센트 계산기", "할인율, 증감률, 비율", "퍼센트 백분율 할인율 증감률 비율")),
            popular(tool("unit_converter", "단위 변환기", "평수, 길이, 무게, 온도", "단위 변환 평수 제곱미터 길이 무게 온도 환산")),
            new(tool("bmi_calculator", "BMI 계산기", "체질량지수와 비만도", "bmi 체질량지수 비만도 키 몸무게")),
            new(tool(
                "hourly_wage_calculator",
                "시급 계산기",
                "주휴수당, 월급·연봉 환산",
                "시급 계산기 시급계산 주휴수당 최저임금 최저시급 알바 월급 연봉 시급 환산 주급 2027",
            )),
            new(tool("severance_calculator", "퇴직금 계산기", "평균임금과 퇴직금", "퇴직금 평균임금 재직일수 퇴직 계산")),
            new(tool(
                "unemployment_benefit_calculator",
                "실업급여 계산기",
                "구직급여 하루 금액, 받는 기간",
                "실업급여 구직급여 계산 상한액 하한액 소정급여일수 수급 조건 고용보험 퇴사",
            )),
            new(tool(
                "lunar_converter",
                "음력 양력 변환기",
                "음력 생일 양력 날짜, 윤달, 띠",
                "음력 양력 변환 음력양력변환 양력 음력 변환기 음력 생일 양력 날짜 윤달 띠 간지 일진 음력 달력 설날 추석 날짜 만세력 lunar",
            )),
            new(tool(
                "moving_days",
                "손 없는 날",
                "이사 날짜, 주말 손 없는 날",
                "손없는날 손 없는 날 이사 날짜 이사하기 좋은 날 길일 이사 택일 주말 손없는날 2027 moving",
            )),
            new(tool(
                "solar_terms",
                "24절기·복날",
                "입춘·동지·초복 날짜와 시각",
                "24절기 절기 입춘 우수 경칩 춘분 청명 하지 입추 처서 추분 입동 동지 복날 초복 중복 말복 한식 2027 solar terms",
            )),
            new(tool(
                "age_calculator",
                "만 나이 계산기",
                "만 나이, 연 나이, 띠",
                "만나이 만 나이 나이 계산 연나이 띠 생일 국민연금 수령 나이",
            )),
            new(tool(
                "vat_calculator",
                "부가세 계산기",
                "공급가액, 간이과세 납부세액",
                "부가세 부가가치세 공급가액 vat 간이과세자 일반과세자 10%",
            )),
            new(tool(
                "pyeong_calculator",
                "평수 계산기",
                "㎡ 평 변환, 아파트 평형",
                "평수 평 제곱미터 ㎡ 면적 아파트 평형 전용면적 공급면적 전용률",
            )),
            new(tool(
                "prepayment_fee_calculator",
                "중도상환수수료 계산기",
                "대출 조기상환 수수료",
                "중도상환수수료 중도상환 조기상환 대출 수수료 면제 3년",
            )),
            new(tool(
                "acquisition_tax_calculator",
                "취득세 계산기",
                "아파트·주택 취득세, 다주택 중과",
                "취득세 아파트 주택 부동산 취등록세 지방교육세 농어촌특별세 생애최초 감면 다주택 중과 오피스텔",
            )),
            new(tool(
                "car_tax_calculator",
                "자동차세 계산기",
                "연납 할인, 배기량별 세액",
                "자동차세 연납 할인 1월 연납 신청 배기량 cc 차령 경감 지방교육세 전기차 경차 위택스 이택스 2027",
            )),
            new(tool(
                "brokerage_fee_calculator",
                "부동산 중개수수료 계산기",
                "복비, 매매·전세·월세 요율",
                "중개수수료 복비 중개보수 부동산 수수료 요율표 매매 전세 월세 오피스텔",
            )),
            new(tool(
                "year_end_tax_calculator",
                "연말정산 계산기",
                "13월의 월급 환급액 미리 보기",
                "연말정산 환급 환급액 계산기 13월의 월급 소득공제 세액공제 신용카드 의료비 교육비 월세 연금저축 irp 간소화",
            )),
            new(tool(
                "rent_conversion_calculator",
                "전월세 전환율 계산기",
                "전세↔월세 전환율, 법정 상한",
                "전월세 전환율 전세 월세 전환 보증금 월세 계산 법정 상한 기준금리 반전세",
            )),
            new(tool(
                "public_holidays",
                "2027 공휴일·연휴 달력",
                "대체공휴일, 연차 활용 추천",
                "공휴일 2027 2027년 공휴일 연휴 대체공휴일 연차 꿀팁 달력 2027달력 설날 추석 빨간날 황금연휴 징검다리",
            )),
            new(tool("savings_calculator", "적금 이자 계산기", "예금·적금 세후 이자", "적금 예금 이자 단리 복리 월복리 이자소득세 만기")),
        ],
    },
    ToolCategory {
        slug: "documents",
        title: "문서·도구",
        description: "글자수 세기, 이미지 압축, PDF 합치기·나누기, HWPX 변환, 정규식 테스트, 웹캠·마이크 확인까지 업로드 없이 브라우저에서 처리하는 도구입니다.",
        tools: &[
            popular(tool("character_counter", "글자수 세기", "자소서 공백 포함·제외, 바이트", "글자수 글자 수 세기 자소서 바이트 공백")),
            popular(tool(
                "image_compressor",
                "이미지 압축",
                "사진 용량 줄이기, WebP 변환",
                "이미지 사진 압축 용량 줄이기 리사이즈 webp jpg png",
            )),
            popular(tool("pdf_tools", "PDF 합치기·나누기", "병합, 분할, 페이지 추출", "pdf 합치기 병합 나누기 분할 페이지")),
            new(tool("hwp_converter", "HWPX 변환기", "한글 문서 텍스트 추출·변환", "hwp hwpx 한글 문서 변환 텍스트")),
            tool("regex_tester", "정규식 테스터", "정규표현식 매칭·치환 확인", "정규식 정규표현식 regex 테스트 매칭"),
            new(tool("webcam_test", "웹캠 테스트", "카메라·마이크 작동 확인", "웹캠 카메라 마이크 테스트 확인 캠 화상")),
        ],
    },
    ToolCategory {
        slug: "finance",
        title: "금융",
        description: "오늘 환율과 환율 계산기, 공시, 공모주 청약 일정, 배당·ETF, 금리, 예금·적금·대출 금리 비교, 코스피·국제유가 등 금융 정보를 한곳에서 확인합니다. 투자 권유가 아닙니다.",
        tools: &[
            popular(tool(
                "exchange_rate",
                "환율 조회·계산기",
                "달러·엔화·유로 오늘 환율",
                "환율 달러 엔화 유로 위안 베트남 환전 계산기 매매기준율 원달러 오늘환율",
            )),
            new(tool(
                "deposit_rates",
                "예금 금리 비교",
                "은행·저축은행별 기본금리 순위",
                "예금 금리 비교 정기예금 금리 높은 은행 저축은행 예금 이자 계산 특판",
            )),
            new(tool(
                "savings_rates",
                "적금 금리 비교",
                "은행·저축은행별 기본금리 순위",
                "적금 금리 비교 적금 추천 적금 이자 높은 은행 자유적립식 정액적립식",
            )),
            new(tool(
                "mortgage_rates",
                "주담대 금리 비교",
                "은행별 주택담보대출 금리",
                "주택담보대출 금리 비교 주담대 금리 아파트 담보대출 고정금리 변동금리",
            )),
            new(tool("jeonse_loan_rates", "전세대출 금리 비교", "은행별 전세자금대출 금리", "전세자금대출 금리 비교 전세대출 금리 은행별")),
            new(tool(
                "credit_loan_rates",
                "신용대출 금리 비교",
                "신용점수별 은행 신용대출 금리",
                "신용대출 금리 비교 신용점수별 대출 금리 마이너스통장 은행",
            )),
            new(tool(
                "real_exchange_rate",
                "실질실효환율 순위",
                "원화·엔화·달러 실질 가치, 64개국 비교",
                "실질실효환율 순위 원화 실질실효환율 엔화 실질실효환율 달러 실질실효환율 통화가치 순위 원화 가치 순위 실질환율 환율 고평가 저평가 bis reer real effective exchange rate",
            )),
            new(tool(
                "stock_index",
                "코스피·코스닥 지수",
                "종가, 거래대금, 시가총액",
                "코스피 코스닥 지수 종가 주가지수 거래대금 시가총액 증시",
            )),
            new(tool(
                "gold_price",
                "금 시세",
                "1g·한 돈 가격, 18K·14K, 금값 계산기",
                "금 시세 오늘 금시세 금값 금값시세 금 한 돈 가격 금 한돈 순금 24k 18k 14k 금값 계산기 krx 금시장 금 1g gold price",
            )),
            new(tool(
                "finance_calendar",
                "2027 금융 일정",
                "금통위·FOMC·CPI·고용·GDP 발표일",
                "2027 금융 일정 경제 일정 금통위 일정 금융통화위원회 fomc 일정 fomc 한국시간 미국 cpi 발표일 고용보고서 발표일 pce 발표일 gdp 발표일 기준금리 발표일 경제지표 캘린더 economic calendar",
            )),
            new(tool("oil_price", "국제유가", "WTI·브렌트유, 리터당 원화", "국제유가 유가 wti 브렌트유 원유 가격 배럴")),
            new(tool(
                "interest_rates",
                "오늘 금리",
                "기준금리, 국고채, 예금·대출 금리",
                "금리 기준금리 국고채 금리 cd금리 예금금리 대출금리 주담대 금리 신용대출 금리 회사채",
            )),
            new(tool(
                "apt_subscription",
                "아파트 청약 일정",
                "청약 경쟁률·당첨 가점·분양가",
                "아파트 청약 일정 서울 청약 일정 경기 청약 청약홈 분양 일정 청약 경쟁률 당첨 가점 커트라인 분양가 무순위 줍줍 잔여세대 특별공급",
            )),
            new(tool(
                "apt_trade",
                "아파트 실거래가",
                "매매·전월세 실거래가, 전세가율, 주간 동향",
                "아파트 실거래가 매매 실거래가 조회 아파트 시세 거래량 신고가 국토부 실거래가 평당가 전월세 실거래가 전세 시세 월세 전세가율 깡통전세 주간 아파트 가격 동향 아파트값 변동률 한국부동산원",
            )),
            new(tool(
                "world_house_prices",
                "세계 집값 순위",
                "57개국 집값 상승률, 가계부채 비율 비교",
                "세계 집값 상승률 순위 나라별 집값 국가별 집값 상승률 한국 집값 세계 순위 미국 집값 일본 집값 중국 집값 실질 집값 가계부채 비율 순위 gdp 대비 가계부채 oecd 가계부채 bis house price",
            )),
            new(tool(
                "my_apt",
                "내 관심 아파트",
                "오늘 올라온 실거래가, 신고가 단지, 관심 단지 저장",
                "내 관심 아파트 관심 단지 저장 오늘 올라온 실거래가 오늘 실거래가 신고가 아파트 신고가 단지 최고가 경신 아파트 최고가 대비 전세가율 변화 가입 없이",
            )),
            new(tool(
                "us_interest_rates",
                "미국 금리",
                "미국 기준금리, 미국채 10년물, 한미 금리차",
                "미국 금리 미국 기준금리 연준 fomc 미국채 10년물 국채금리 한미 금리차 장단기 금리차 수익률 곡선",
            )),
            new(tool(
                "us_economy",
                "미국 경제지표",
                "미국 CPI·PCE 물가, 실업률, 고용, 달러지수",
                "미국 경제지표 미국 cpi 미국 소비자물가 근원 cpi pce 근원 pce 미국 실업률 비농업 고용 고용보고서 달러지수 달러인덱스 cpi 발표일",
            )),
            new(tool(
                "ipo",
                "공모주 청약 일정",
                "공모가, 주관사, 청약·납입일",
                "공모주 청약 일정 공모가 주관사 증권신고서 ipo 상장 균등배정 증거금",
            )),
            new(tool(
                "finance_dashboard",
                "금융 정보 허브",
                "환율·증시·한미 금리·서울 아파트 한 화면",
                "금융 정보 허브 시장 모니터 오늘의 시장 시황 환율 코스피 금리 국고채 미국채 한미 금리차 장단기 금리차 수익률 곡선 유가 서울 아파트 공시 dart 공모주 청약 일정 원자재",
            )),
            tool(
                "etf",
                "배당 ETF 분배금",
                "분배금·지급일·세후 배당금 계산",
                "배당 etf 분배금 지급일 배당금 배당일 배당락일 배당 주기 월배당 etf 미국 배당 etf 배당금 계산기 세후 배당금 원천징수 jepi",
            ),
        ],
    },
    ToolCategory {
        slug: "originals",
        title: "재미·발견",
        description: "Unlucky Strike가 직접 만든 서비스입니다. 생년월일과 열 가지 질문으로 내 유형을 보는 사주 성격 테스트, CD 안쪽 코드로 제조 공장과 판본을 확인하는 CD 판본 해독기를 제공합니다.",
        tools: &[
            popular(tool(
                "saju_test",
                "사주 성격 테스트",
                "생년월일·10문항으로 보는 내 유형",
                "사주 성격 테스트 심리테스트 성향 일간 오행 만세력 사주팔자 무료사주 궁합 일주 mbti",
            )),
            new(tool(
                "cd_pressing_decoder",
                "CD 판본 해독기",
                "IFPI 코드·매트릭스로 공장·초판 확인",
                "cd 판본 초판 재판 재발매 구별 확인 ifpi 코드 sid 몰드 마스터링 매트릭스 런아웃 각인 내경 프레스 공장 음반 수집 바코드 pressing matrix runout",
            )),
        ],
    },
    ToolCategory {
        slug: "games",
        title: "게임·모임",
        description: "사다리타기, 팀 나누기, 룰렛, 정산 같은 모임 도구, 로또 번호 생성기와 로또 당첨번호·번호 통계, 2048, 지뢰찾기, 솔리테어 퍼즐 게임입니다.",
        tools: &[
            popular(tool(
                "gathering_tools",
                "모임 한판",
                "사다리타기, 팀 나누기, 룰렛, 정산",
                "사다리타기 사다리 팀 나누기 룰렛 제비뽑기 정산 n빵 더치페이",
            )),
            new(tool(
                "lotto_number_generator",
                "로또 번호 생성기",
                "로또 번호 추천, 실수령액",
                "로또 번호 생성기 추천 자동 6/45 당첨금 실수령액 세금 고정수 제외수",
            )),
            new(tool(
                "lotto_results",
                "로또 당첨번호",
                "회차별 당첨번호, 번호 통계",
                "로또 당첨번호 조회 이번주 회차별 결과 1등 당첨금 당첨자 보너스 내 번호 당첨 확인 통계 많이 나온 번호 안 나온 번호",
            )),
            tool("puzzle_arcade", "퍼즐 아케이드", "브라우저 퍼즐 게임 모음", "퍼즐 게임 아케이드"),
            tool("game_2048", "2048", "숫자 합치기 퍼즐", "2048 게임 퍼즐"),
            tool("game_minesweeper", "지뢰찾기", "클래식 지뢰찾기", "지뢰찾기 게임 minesweeper"),
            tool("game_memory", "카드 짝맞추기", "기억력 카드 게임", "카드 짝 맞추기 기억력 게임"),
            new(tool("game_solitaire", "솔리테어", "클론다이크 카드 게임", "솔리테어 카드 게임 solitaire")),
        ],
    },
    ToolCategory {
        slug: "apps",
        title: "앱·프로그램",
        description: "Unlucky Strike가 직접 만든, 내려받아 설치해 쓰는 무료 앱과 프로그램입니다. 사진과 동영상을 한꺼번에 변환하는 맥·리눅스 명령줄 프로그램 incoming의 최신 버전과 다운로드를 제공합니다.",
        tools: &[new(tool(
            "incoming",
            "incoming",
            "사진·동영상 일괄 변환 (맥·리눅스)",
            "incoming 사진 이미지 동영상 일괄 변환 압축 해제 파일 정리 터미널 명령줄 cli 맥 macos 리눅스 linux homebrew handbrake ffmpeg imagemagick 다운로드",
        ))],
    },
];

impl Tool {
    pub fn url(&self) -> String {
        let args: Vec<String> = self.arg.iter().map(|a| a.to_string()).collect();
        reverse(self.url_name, &args).expect("catalog tool must resolve")
    }
    fn matches(&self, url_name: &str, args: &[String]) -> bool {
        self.url_name == url_name
            && match self.arg {
                Some(a) => args.len() == 1 && args[0] == a,
                None => args.is_empty(),
            }
    }
    pub fn view(&self) -> ToolView {
        ToolView {
            title: self.title,
            summary: self.summary,
            keywords: self.keywords,
            url: self.url(),
            popular: self.popular,
            is_new: self.is_new,
        }
    }
}

impl ToolCategory {
    pub fn url(&self) -> String {
        format!("/tools/{}/", self.slug)
    }
    pub fn view(&self) -> CategoryView {
        CategoryView {
            slug: self.slug,
            title: self.title,
            description: self.description,
            url: self.url(),
            tools: self.tools.iter().map(Tool::view).collect(),
        }
    }
}

#[derive(Serialize, Clone)]
pub struct ToolView {
    pub title: &'static str,
    pub summary: &'static str,
    pub keywords: &'static str,
    pub url: String,
    pub popular: bool,
    pub is_new: bool,
}

#[derive(Serialize, Clone)]
pub struct CategoryView {
    pub slug: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub url: String,
    pub tools: Vec<ToolView>,
}

pub fn category_by_slug(slug: &str) -> Option<&'static ToolCategory> {
    CATEGORIES.iter().find(|c| c.slug == slug)
}

pub fn all_tools() -> impl Iterator<Item = &'static Tool> {
    CATEGORIES.iter().flat_map(|c| c.tools.iter())
}

pub fn popular_tools() -> Vec<ToolView> {
    all_tools().filter(|t| t.popular).map(Tool::view).collect()
}

pub fn new_tools() -> Vec<ToolView> {
    all_tools().filter(|t| t.is_new).map(Tool::view).collect()
}

/// (tool, category) for a resolved route, Django's `find_tool`.
/// Arguments that are not strings in Django (int converters) never match.
pub fn find_tool(url_name: &str, args: &[String]) -> Option<(&'static Tool, &'static ToolCategory)> {
    // Per-currency rate pages sit under the exchange rate tool.
    let (url_name, args) = match url_name {
        "exchange_rate_currency" | "exchange_rate_amount" => ("exchange_rate", &[][..]),
        "ipo_detail" => ("ipo", &[][..]),
        "apt_subscription_detail" => ("apt_subscription", &[][..]),
        "apt_trade_region" | "apt_complex" => ("apt_trade", &[][..]),
        "salary_table" | "salary_amount" => ("salary_calculator", &[][..]),
        "saju_type" => ("saju_test", &[][..]),
        "lunar_converter_year" => ("lunar_converter", &[][..]),
        "moving_days_year" => ("moving_days", &[][..]),
        "solar_terms_year" => ("solar_terms", &[][..]),
        "stock_index_detail" => ("stock_index", &[][..]),
        _ => (url_name, args),
    };
    for category in CATEGORIES {
        for tool in category.tools {
            if tool.matches(url_name, args) {
                return Some((tool, category));
            }
        }
    }
    None
}

/// Hand-picked next steps for a tool, across categories: what a visitor of
/// that page most likely wants next. Listed before same-category tools.
pub static SEE_ALSO: &[(&str, &[&str])] = &[
    ("salary_calculator", &["year_end_tax_calculator", "severance_calculator", "unemployment_benefit_calculator", "savings_rates"]),
    ("year_end_tax_calculator", &["salary_calculator", "savings_calculator", "deposit_rates", "severance_calculator"]),
    ("hourly_wage_calculator", &["salary_calculator", "severance_calculator", "unemployment_benefit_calculator"]),
    ("severance_calculator", &["unemployment_benefit_calculator", "salary_calculator", "year_end_tax_calculator", "deposit_rates"]),
    ("unemployment_benefit_calculator", &["severance_calculator", "salary_calculator", "age_calculator"]),
    ("loan_calculator", &["mortgage_rates", "credit_loan_rates", "prepayment_fee_calculator", "interest_rates"]),
    ("prepayment_fee_calculator", &["loan_calculator", "mortgage_rates", "credit_loan_rates"]),
    ("savings_calculator", &["deposit_rates", "savings_rates", "year_end_tax_calculator", "interest_rates"]),
    ("car_tax_calculator", &["acquisition_tax_calculator", "oil_price", "loan_calculator", "public_holidays"]),
    ("acquisition_tax_calculator", &["apt_trade", "brokerage_fee_calculator", "mortgage_rates", "pyeong_calculator"]),
    ("brokerage_fee_calculator", &["acquisition_tax_calculator", "rent_conversion_calculator", "jeonse_loan_rates"]),
    ("rent_conversion_calculator", &["jeonse_loan_rates", "year_end_tax_calculator", "interest_rates", "brokerage_fee_calculator"]),
    ("pyeong_calculator", &["apt_trade", "acquisition_tax_calculator", "brokerage_fee_calculator", "unit_converter"]),
    ("age_calculator", &["lunar_converter", "saju_test", "date_calculator"]),
    ("lunar_converter", &["moving_days", "solar_terms", "age_calculator", "saju_test", "public_holidays", "date_calculator"]),
    ("moving_days", &["lunar_converter", "public_holidays", "solar_terms", "brokerage_fee_calculator", "jeonse_loan_rates"]),
    ("solar_terms", &["lunar_converter", "moving_days", "public_holidays", "saju_test", "date_calculator"]),
    ("date_calculator", &["public_holidays", "lunar_converter", "age_calculator"]),
    (
        "public_holidays",
        &["year_end_tax_calculator", "lunar_converter", "moving_days", "solar_terms", "salary_calculator", "date_calculator"],
    ),
    ("lotto_number_generator", &["lotto_results", "saju_test", "percentage_calculator"]),
    ("lotto_results", &["lotto_number_generator", "saju_test"]),
    ("exchange_rate", &["real_exchange_rate", "stock_index", "interest_rates", "oil_price"]),
    ("real_exchange_rate", &["exchange_rate", "us_interest_rates", "interest_rates", "us_economy"]),
    ("stock_index", &["exchange_rate", "ipo"]),
    ("interest_rates", &["us_interest_rates", "finance_calendar", "deposit_rates", "mortgage_rates", "loan_calculator"]),
    ("us_interest_rates", &["us_economy", "finance_calendar", "interest_rates", "exchange_rate", "stock_index"]),
    ("finance_calendar", &["us_economy", "interest_rates", "us_interest_rates", "public_holidays"]),
    ("us_economy", &["finance_calendar", "us_interest_rates", "exchange_rate", "interest_rates", "stock_index"]),
    ("deposit_rates", &["savings_rates", "savings_calculator", "interest_rates"]),
    ("savings_rates", &["deposit_rates", "savings_calculator", "interest_rates"]),
    ("mortgage_rates", &["loan_calculator", "apt_trade", "acquisition_tax_calculator", "prepayment_fee_calculator"]),
    ("jeonse_loan_rates", &["rent_conversion_calculator", "brokerage_fee_calculator", "loan_calculator"]),
    ("credit_loan_rates", &["loan_calculator", "prepayment_fee_calculator", "interest_rates"]),
    ("ipo", &["stock_index", "finance_dashboard"]),
    ("apt_subscription", &["apt_trade", "mortgage_rates", "acquisition_tax_calculator", "loan_calculator"]),
    ("my_apt", &["apt_trade", "apt_subscription", "mortgage_rates", "jeonse_loan_rates", "acquisition_tax_calculator"]),
    ("world_house_prices", &["apt_trade", "my_apt", "mortgage_rates", "interest_rates", "real_exchange_rate"]),
    (
        "apt_trade",
        &["my_apt", "apt_subscription", "world_house_prices", "jeonse_loan_rates", "acquisition_tax_calculator", "mortgage_rates"],
    ),
    ("gold_price", &["exchange_rate", "us_interest_rates", "stock_index", "oil_price"]),
    ("oil_price", &["gold_price", "exchange_rate", "stock_index"]),
    ("cd_pressing_decoder", &["saju_test", "lunar_converter"]),
    ("incoming", &["image_compressor", "webcam_test", "regex_tester"]),
    ("saju_test", &["lunar_converter", "age_calculator", "lotto_number_generator"]),
];

/// Blog posts that go with a tool, by number or by slug (a new post gets its
/// number only in the production database). Shown beside the tool, and the
/// tools under the post. Posts that do not exist or are not published are
/// skipped.
pub static GUIDES: &[(&str, &[&str])] = &[
    ("year_end_tax_calculator", &["year-end-tax-simplified-service-documents", "year-end-tax-dependent-deduction", "391"]),
    ("salary_calculator", &["391", "year-end-tax-dependent-deduction"]),
    ("age_calculator", &["390", "year-end-tax-dependent-deduction"]),
    ("rent_conversion_calculator", &["year-end-tax-simplified-service-documents"]),
    ("loan_calculator", &["387"]),
    ("character_counter", &["388"]),
    ("pyeong_calculator", &["389"]),
    ("image_compressor", &["392"]),
];

pub fn guides(url_name: &str) -> &'static [&'static str] {
    GUIDES.iter().find(|(name, _)| *name == url_name).map(|(_, posts)| *posts).unwrap_or(&[])
}

/// The tools whose guides include this post.
pub fn tools_for_post(id: i64, slug: &str) -> Vec<&'static str> {
    let number = id.to_string();
    GUIDES.iter().filter(|(_, posts)| posts.iter().any(|p| *p == number || *p == slug)).map(|(name, _)| *name).collect()
}

/// Curated next steps first, then other tools in the same category, then
/// popular tools elsewhere.
pub fn related_tools(tool: &Tool, category: &ToolCategory, limit: usize) -> Vec<ToolView> {
    let same = |a: &Tool, b: &Tool| a.url_name == b.url_name && a.arg == b.arg;
    let curated = SEE_ALSO.iter().find(|(name, _)| *name == tool.url_name && tool.arg.is_none()).map(|(_, l)| *l).unwrap_or(&[]);
    let mut related: Vec<&Tool> = curated.iter().filter_map(|name| all_tools().find(|t| t.url_name == *name && t.arg.is_none())).collect();
    let rest = category.tools.iter().chain(all_tools().filter(|t| t.popular));
    for t in rest {
        if !same(t, tool) && !related.iter().any(|r| same(r, t)) {
            related.push(t);
        }
    }
    related.into_iter().take(limit).map(Tool::view).collect()
}

/// A few tools from another category, for the "다른 곳에 없는" sidebar box.
pub fn originals() -> Vec<ToolView> {
    category_by_slug("originals").map(|c| c.tools.iter().map(Tool::view).collect()).unwrap_or_default()
}

pub fn search_tools(query: &str) -> Vec<(ToolView, &'static str)> {
    let terms: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    for category in CATEGORIES {
        for tool in category.tools {
            let haystack = [tool.title, tool.summary, tool.keywords, category.title].join(" ").to_lowercase();
            if terms.iter().all(|term| haystack.contains(term.as_str())) {
                results.push((tool.view(), category.title));
            }
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_link_resolves() {
        for t in all_tools() {
            assert!(t.url().starts_with('/'));
        }
        assert_eq!(find_tool("webcam_test", &[]).unwrap().0.title, "웹캠 테스트");
        assert!(find_tool("blog_detail", &["1".into()]).is_none());
    }

    #[test]
    fn see_also_names_exist_and_lead_related() {
        for (name, list) in SEE_ALSO {
            assert!(find_tool(name, &[]).is_some(), "{name}");
            for n in *list {
                assert!(find_tool(n, &[]).is_some(), "{n}");
                assert_ne!(n, name);
            }
        }
        let (t, c) = find_tool("salary_calculator", &[]).unwrap();
        let r = related_tools(t, c, 6);
        assert_eq!(r[0].title, "연말정산 계산기");
        assert_eq!(r.len(), 6);
        let (t, c) = find_tool("year_end_tax_calculator", &[]).unwrap();
        assert_eq!(c.slug, "calculators");
        assert!(related_tools(t, c, 6).iter().all(|v| v.title != t.title));
    }

    #[test]
    fn guides_name_real_tools() {
        for (name, _) in GUIDES {
            assert!(find_tool(name, &[]).is_some(), "{name}");
        }
        assert_eq!(tools_for_post(391, "anything"), ["year_end_tax_calculator", "salary_calculator"]);
        assert_eq!(
            tools_for_post(1, "year-end-tax-simplified-service-documents"),
            ["year_end_tax_calculator", "rent_conversion_calculator"]
        );
        assert!(tools_for_post(39, "").is_empty());
    }

    #[test]
    fn search_matches_all_terms() {
        let r = search_tools("대출 이자");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0.url, "/projects/loan-calculator/");
    }
}
