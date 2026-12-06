"""
Site-wide catalog of tool pages, grouped by category.

One source of truth for the global navigation, the /tools/ hub and category
pages, the home portal, breadcrumbs, related-tool links, the footer and site
search. Tool URLs themselves stay where they are (mostly /projects/...);
adding a tool here only links it, it does not change its address.
"""
from dataclasses import dataclass, field

from django.urls import reverse


@dataclass(frozen=True)
class Tool:
    url_name: str
    title: str
    summary: str
    keywords: str = ""
    args: tuple = ()
    popular: bool = False
    is_new: bool = False

    @property
    def url(self):
        return reverse(self.url_name, args=self.args)

    @property
    def key(self):
        return (self.url_name, self.args)


@dataclass(frozen=True)
class ToolCategory:
    slug: str
    title: str
    description: str
    tools: tuple = field(default_factory=tuple)

    @property
    def url(self):
        return reverse("tools_category", args=(self.slug,))


CATEGORIES = (
    ToolCategory(
        slug="calculators",
        title="계산기",
        description="날짜, 대출 이자, 퍼센트, BMI 계산과 단위 변환을 바로 할 수 있는 무료 계산기 모음입니다.",
        tools=(
            Tool("date_calculator", "날짜 계산기", "D-day, 근속일수, 만 나이",
                 "디데이 d-day 날짜 일수 근속 만나이 나이 기념일", popular=True),
            Tool("loan_calculator", "대출 이자 계산기", "월 상환금과 총 이자",
                 "대출 이자 원리금 균등 상환 주택담보 신용대출", popular=True),
            Tool("percentage_calculator", "퍼센트 계산기", "할인율, 증감률, 비율",
                 "퍼센트 백분율 할인율 증감률 비율", popular=True),
            Tool("bmi_calculator", "BMI 계산기", "체질량지수와 비만도",
                 "bmi 체질량지수 비만도 키 몸무게", is_new=True),
            Tool("unit_converter", "단위 변환기", "평수, 길이, 무게, 온도",
                 "단위 변환 평수 제곱미터 길이 무게 온도 환산", popular=True),
        ),
    ),
    ToolCategory(
        slug="documents",
        title="문서·이미지",
        description="글자수 세기, 이미지 압축, PDF 합치기·나누기, HWPX 변환까지 업로드 없이 브라우저에서 처리하는 문서 도구입니다.",
        tools=(
            Tool("character_counter", "글자수 세기", "자소서 공백 포함·제외, 바이트",
                 "글자수 글자 수 세기 자소서 바이트 공백", popular=True),
            Tool("image_compressor", "이미지 압축", "사진 용량 줄이기, WebP 변환",
                 "이미지 사진 압축 용량 줄이기 리사이즈 webp jpg png", popular=True),
            Tool("pdf_tools", "PDF 합치기·나누기", "병합, 분할, 페이지 추출",
                 "pdf 합치기 병합 나누기 분할 페이지", popular=True),
            Tool("hwp_converter", "HWPX 변환기", "한글 문서 텍스트 추출·변환",
                 "hwp hwpx 한글 문서 변환 텍스트", is_new=True),
        ),
    ),
    ToolCategory(
        slug="developer",
        title="개발 도구",
        description="정규식 테스트, 웹캠 확인, 서버 상태 모니터링처럼 개발과 점검에 쓰는 도구입니다.",
        tools=(
            Tool("regex_tester", "정규식 테스터", "정규표현식 매칭·치환 확인",
                 "정규식 정규표현식 regex 테스트 매칭"),
            Tool("project_detail", "웹캠 테스트", "카메라 작동 확인",
                 "웹캠 카메라 테스트 확인", args=("open-webcam-test",)),
            Tool("system_monitoring", "시스템 모니터링", "라즈베리파이 서버 상태",
                 "시스템 모니터링 cpu 메모리 서버 라즈베리파이"),
        ),
    ),
    ToolCategory(
        slug="finance",
        title="금융",
        description="공시, 공모주 청약 일정, 배당·ETF, 환율과 금리 등 금융 정보를 한곳에서 확인합니다. 투자 권유가 아닙니다.",
        tools=(
            Tool("finance_dashboard", "금융 정보 허브", "공시, 공모주·배당 일정, 환율·금리",
                 "금융 공시 dart 공모주 청약 일정 환율 금리 원자재"),
            Tool("etf", "배당·ETF 정보", "ETF 배당 지급 이력",
                 "배당 etf 분배금 지급일 배당금"),
        ),
    ),
    ToolCategory(
        slug="games",
        title="게임·모임",
        description="사다리타기, 팀 나누기, 룰렛, 정산 같은 모임 도구와 2048, 지뢰찾기, 솔리테어 퍼즐 게임입니다.",
        tools=(
            Tool("gathering_tools", "모임 한판", "사다리타기, 팀 나누기, 룰렛, 정산",
                 "사다리타기 사다리 팀 나누기 룰렛 제비뽑기 정산 n빵 더치페이", popular=True),
            Tool("puzzle_arcade", "퍼즐 아케이드", "브라우저 퍼즐 게임 모음",
                 "퍼즐 게임 아케이드"),
            Tool("game_2048", "2048", "숫자 합치기 퍼즐", "2048 게임 퍼즐"),
            Tool("game_minesweeper", "지뢰찾기", "클래식 지뢰찾기", "지뢰찾기 게임 minesweeper"),
            Tool("game_memory", "카드 짝맞추기", "기억력 카드 게임", "카드 짝 맞추기 기억력 게임"),
            Tool("game_solitaire", "솔리테어", "클론다이크 카드 게임",
                 "솔리테어 카드 게임 solitaire", is_new=True),
        ),
    ),
)

# Portfolio projects: listed under /projects/, not under /tools/.
PROJECTS = (
    Tool("project_detail", "Object Detection", "모바일 실시간 객체 탐지",
         "객체 탐지 object detection 딥러닝", args=("object-detection",)),
    Tool("project_detail", "Raspberry Pi Lab", "딥러닝 흡연 감지 CCTV",
         "라즈베리파이 raspberry pi cctv", args=("raspberry-pi-lab",)),
    Tool("project_detail", "jADAS", "운전자 보조 시스템 딥러닝",
         "adas 자율주행 운전자 보조", args=("deep-learning-for-advanced-driver-assistance-system-applications",)),
    Tool("project_detail", "Image Processing", "이미지 처리 예제",
         "이미지 처리 영상 처리 opencv", args=("image-processing",)),
    Tool("project_detail", "Cognitive Services", "Azure 인지 서비스 API",
         "azure cognitive services api", args=("cognitive-services",)),
)

CATEGORY_BY_SLUG = {category.slug: category for category in CATEGORIES}

_TOOL_INDEX = {
    tool.key: (tool, category)
    for category in CATEGORIES
    for tool in category.tools
}


def all_tools():
    return [tool for category in CATEGORIES for tool in category.tools]


def popular_tools():
    return [tool for tool in all_tools() if tool.popular]


def new_tools():
    return [tool for tool in all_tools() if tool.is_new]


def find_tool(url_name, args=()):
    """Return (tool, category) for a resolved URL, or (None, None)."""
    return _TOOL_INDEX.get((url_name, tuple(args)), (None, None))


def related_tools(tool, category, limit=5):
    """Other tools in the same category first, then popular tools elsewhere."""
    related = [item for item in category.tools if item.key != tool.key]
    related += [item for item in popular_tools() if item.key != tool.key and item not in related]
    return related[:limit]


def search_tools(query):
    terms = query.lower().split()
    if not terms:
        return []
    results = []
    for category in CATEGORIES:
        for tool in category.tools:
            haystack = " ".join((tool.title, tool.summary, tool.keywords, category.title)).lower()
            if all(term in haystack for term in terms):
                results.append((tool, category))
    return results
