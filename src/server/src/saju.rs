//! 사주 성격 테스트: the ten day-master (일간) types, the five elements and
//! how a quiz element relates to a day master. Content only; the 만세력
//! calculation runs in the browser (`static/projects/js/saju-personality-test.js`).

use serde::Serialize;

#[derive(Serialize)]
pub struct Element {
    pub slug: &'static str,
    pub name: &'static str,
    pub hanja: &'static str,
    /// Adjective for the quiz result headline ("생각이 깊은 큰 나무").
    pub modifier: &'static str,
    pub color_name: &'static str,
    pub color: &'static str,
    pub direction: &'static str,
    pub numbers: &'static str,
    pub season: &'static str,
    pub lucky: &'static str,
    pub keyword: &'static str,
}

pub const ELEMENTS: [Element; 5] = [
    Element {
        slug: "wood",
        name: "목",
        hanja: "木",
        modifier: "성장하는",
        color_name: "초록·청색",
        color: "#2e7d32",
        direction: "동쪽",
        numbers: "3, 8",
        season: "봄",
        lucky: "화분 키우기, 나무 소재 소품, 아침 산책",
        keyword: "성장, 시작, 배움",
    },
    Element {
        slug: "fire",
        name: "화",
        hanja: "火",
        modifier: "열정적인",
        color_name: "빨강·주황",
        color: "#c62828",
        direction: "남쪽",
        numbers: "2, 7",
        season: "여름",
        lucky: "햇볕 쬐기, 밝은 조명, 캔들",
        keyword: "열정, 표현, 사교",
    },
    Element {
        slug: "earth",
        name: "토",
        hanja: "土",
        modifier: "든든한",
        color_name: "노랑·베이지",
        color: "#a1791d",
        direction: "중앙",
        numbers: "5, 10",
        season: "환절기",
        lucky: "도자기 그릇, 등산, 규칙적인 식사",
        keyword: "안정, 신뢰, 포용",
    },
    Element {
        slug: "metal",
        name: "금",
        hanja: "金",
        modifier: "단단한",
        color_name: "흰색·은색",
        color: "#546e7a",
        direction: "서쪽",
        numbers: "4, 9",
        season: "가을",
        lucky: "금속 액세서리, 책상 정리, 손목시계",
        keyword: "결단, 원칙, 정리",
    },
    Element {
        slug: "water",
        name: "수",
        hanja: "水",
        modifier: "생각이 깊은",
        color_name: "검정·남색",
        color: "#1a3d7c",
        direction: "북쪽",
        numbers: "1, 6",
        season: "겨울",
        lucky: "물 자주 마시기, 반신욕, 수영",
        keyword: "지혜, 직관, 유연함",
    },
];

#[derive(Serialize)]
pub struct DayMaster {
    pub slug: &'static str,
    pub stem: &'static str,
    pub hanja: &'static str,
    /// Index into ELEMENTS.
    pub element: usize,
    pub yang: bool,
    pub nature: &'static str,
    pub title: &'static str,
    pub tagline: &'static str,
    pub tags: [&'static str; 3],
    pub summary: &'static str,
    pub strengths: [&'static str; 3],
    pub weaknesses: [&'static str; 3],
    pub work: &'static str,
    pub love: &'static str,
    pub recharge: &'static str,
    pub jobs: &'static str,
}

/// In 천간 order 갑을병정무기경신임계 (index = stem number in the JS).
pub const DAY_MASTERS: [DayMaster; 10] = [
    DayMaster {
        slug: "gap-mok",
        stem: "갑",
        hanja: "甲",
        element: 0,
        yang: true,
        nature: "큰 나무",
        title: "곧게 뻗는 개척자",
        tagline: "한번 정한 방향으로 묵묵히 자라는, 믿고 따라가고 싶은 리더형",
        tags: ["리더십", "추진력", "자존심"],
        summary: "숲에서 가장 먼저 하늘로 솟는 큰 나무처럼 목표가 생기면 곧게 밀고 나갑니다. 정의감이 강하고 약한 사람을 그냥 지나치지 못해 자연스럽게 무리의 중심이 됩니다. 다만 굽히는 법을 배우기까지 시간이 걸려, 자존심이 상하면 쉽게 물러서지 않습니다.",
        strengths: ["새 일을 시작하는 추진력", "흔들리지 않는 원칙과 책임감", "사람을 이끄는 듬직함"],
        weaknesses: ["고집이 세서 타협이 어렵다", "남에게 도움을 청하지 못한다", "한번 꺾이면 회복이 더디다"],
        work: "큰 그림을 그리고 처음 길을 내는 자리에서 빛납니다. 세세한 반복 업무보다 프로젝트를 맡아 키우는 일이 맞습니다.",
        love: "좋아하면 직진하고 상대를 지켜 주려 합니다. 표현이 서툴러 행동으로 보여 주는 편이라, 말로 마음을 확인받고 싶은 상대와는 대화가 필요합니다.",
        recharge: "숲길 산책, 새로운 배움",
        jobs: "창업가, 기획자, 교육자, 관리자",
    },
    DayMaster {
        slug: "eul-mok",
        stem: "을",
        hanja: "乙",
        element: 0,
        yang: false,
        nature: "들꽃",
        title: "어디서든 피어나는 생존가",
        tagline: "부드럽게 휘어지지만 끝내 꽃을 피우는 적응력 만렙형",
        tags: ["적응력", "친화력", "끈기"],
        summary: "보도블록 틈에서도 꽃을 피우는 들꽃처럼 환경이 바뀌어도 금세 자리를 잡습니다. 사람의 마음을 잘 읽고 관계를 엮는 데 능해 어디서든 내 편을 만듭니다. 겉으로는 유순해 보여도 속은 질기고 현실 감각이 뛰어납니다.",
        strengths: ["어떤 환경에도 적응하는 유연함", "사람을 연결하는 친화력", "조용하지만 끝까지 가는 끈기"],
        weaknesses: ["남의 시선에 예민하다", "불안할 때 사람에게 기대려 한다", "속마음을 잘 드러내지 않는다"],
        work: "협상, 영업, 조율처럼 사람 사이를 잇는 일에서 강합니다. 큰 조직 안에서 자기 자리를 찾아 성장하는 데 능숙합니다.",
        love: "다정하고 섬세해 상대가 원하는 것을 먼저 알아챕니다. 함께 있는 시간이 사랑의 언어라 연락이 뜸하면 서운함이 쌓입니다.",
        recharge: "식물 돌보기, 친한 사람과 수다",
        jobs: "마케터, 디자이너, 상담가, 영업 전문가",
    },
    DayMaster {
        slug: "byeong-hwa",
        stem: "병",
        hanja: "丙",
        element: 1,
        yang: true,
        nature: "태양",
        title: "모두를 비추는 태양",
        tagline: "있기만 해도 분위기가 밝아지는 타고난 주인공형",
        tags: ["열정", "솔직함", "존재감"],
        summary: "하늘의 태양처럼 숨김없이 밝고 뜨겁습니다. 감정 표현이 솔직하고 사람을 차별 없이 대해 어디서든 금방 주목받습니다. 시작할 때의 에너지는 누구보다 크지만, 결과를 오래 기다리는 일은 지루해합니다.",
        strengths: ["주변을 밝히는 긍정 에너지", "뒤끝 없는 솔직함", "사람 앞에 서는 자신감"],
        weaknesses: ["흥미가 식으면 금방 손을 놓는다", "말이 앞서 실수할 때가 있다", "관심받지 못하면 쉽게 지친다"],
        work: "발표, 홍보, 방송처럼 드러나는 일이 맞습니다. 새 프로젝트의 불씨를 붙이는 역할에서 가장 큰 성과를 냅니다.",
        love: "좋으면 숨기지 못하고 표현도 크게 합니다. 열정적인 만큼 식는 것도 빨라 보일 수 있으니 꾸준함이 관계를 지켜 줍니다.",
        recharge: "햇볕 아래 운동, 사람 많은 곳에서 놀기",
        jobs: "방송인, 강연자, 영업·홍보, 스타트업 대표",
    },
    DayMaster {
        slug: "jeong-hwa",
        stem: "정",
        hanja: "丁",
        element: 1,
        yang: false,
        nature: "촛불",
        title: "어둠을 밝히는 등불",
        tagline: "조용히, 그러나 오래 곁을 밝혀 주는 따뜻한 집중형",
        tags: ["따뜻함", "집중력", "섬세함"],
        summary: "촛불은 크지 않아도 가까이 있는 사람을 따뜻하게 하고 어둠 속에서 길을 비춥니다. 배려심이 깊고 예의 바르며, 한 가지에 몰입하면 놀라운 집중력을 보입니다. 감정이 섬세해 겉으론 평온해 보여도 속으로 많은 것을 느낍니다.",
        strengths: ["사람을 세심하게 챙기는 배려", "한 분야를 파고드는 집중력", "분위기를 읽는 감수성"],
        weaknesses: ["생각이 많아 걱정을 달고 산다", "서운한 일을 오래 기억한다", "감정 기복이 겉보다 크다"],
        work: "연구, 기획, 창작처럼 깊이가 필요한 일에서 실력을 발휘합니다. 한 사람 한 사람을 돌보는 교육·의료 분야와도 잘 맞습니다.",
        love: "상대의 작은 변화까지 알아채는 다정한 연인입니다. 마음을 쉽게 열지 않지만 한번 열면 오래 깊게 사랑합니다.",
        recharge: "조용한 카페, 캔들 켜고 혼자 쉬기",
        jobs: "연구원, 작가, 교사, 간호사·치료사",
    },
    DayMaster {
        slug: "mu-to",
        stem: "무",
        hanja: "戊",
        element: 2,
        yang: true,
        nature: "큰 산",
        title: "흔들리지 않는 산",
        tagline: "말수는 적어도 곁에 있으면 든든한 버팀목형",
        tags: ["신뢰", "포용력", "뚝심"],
        summary: "넓고 높은 산처럼 쉽게 흔들리지 않고 많은 것을 품습니다. 약속을 중요하게 여기고 묵직하게 자기 자리를 지켜 주변 사람들이 기대게 됩니다. 변화보다 안정을 좋아해 새로운 것을 받아들이기까지 시간이 걸립니다.",
        strengths: ["위기에도 침착한 중심", "사람을 품는 넓은 포용력", "맡은 일을 끝까지 지키는 뚝심"],
        weaknesses: ["변화에 느리게 반응한다", "속마음을 표현하지 않아 오해를 산다", "한번 고집을 부리면 꿈쩍하지 않는다"],
        work: "조직을 안정적으로 운영하고 큰 책임을 맡는 자리가 어울립니다. 부동산, 건설, 공공 분야처럼 오래 쌓는 일에서 강합니다.",
        love: "화려한 이벤트보다 변치 않는 태도로 사랑을 보여 줍니다. 무뚝뚝해 보여도 한번 마음 준 사람은 끝까지 책임집니다.",
        recharge: "등산, 아무 계획 없는 휴식",
        jobs: "공무원, 경영 관리자, 부동산·건설, 금융",
    },
    DayMaster {
        slug: "gi-to",
        stem: "기",
        hanja: "己",
        element: 2,
        yang: false,
        nature: "논밭",
        title: "모든 걸 길러내는 텃밭",
        tagline: "사람과 일을 키워 내는 실속 있는 살림꾼형",
        tags: ["실속", "보살핌", "현실감각"],
        summary: "씨앗을 받아 곡식으로 키워 내는 기름진 밭처럼 사람과 일을 돌보고 키우는 데 재능이 있습니다. 꼼꼼하고 현실적이어서 계획을 실제 결과로 바꿉니다. 남을 챙기느라 정작 자기 몫을 놓치기도 합니다.",
        strengths: ["사람을 키우는 보살핌", "계획을 결과로 만드는 실행력", "돈과 시간을 아끼는 실속"],
        weaknesses: ["걱정이 많고 의심이 깊다", "거절을 잘 못해 일을 떠안는다", "변화 앞에서 계산이 길어진다"],
        work: "관리, 회계, 인사, 교육처럼 사람과 자원을 가꾸는 일에서 믿음을 얻습니다. 작은 것을 차곡차곡 키우는 장기 프로젝트가 맞습니다.",
        love: "말보다 챙김으로 사랑을 표현합니다. 밥은 먹었는지, 아픈 데는 없는지 묻는 것이 이 유형의 고백입니다.",
        recharge: "요리, 화분 가꾸기, 집 정리",
        jobs: "회계·재무, 인사 담당자, 교사, 요리사",
    },
    DayMaster {
        slug: "gyeong-geum",
        stem: "경",
        hanja: "庚",
        element: 3,
        yang: true,
        nature: "강철",
        title: "결단의 강철",
        tagline: "옳다고 믿으면 단칼에 결정하는 의리파 해결사형",
        tags: ["결단력", "의리", "승부욕"],
        summary: "제련을 기다리는 원석이자 단단한 강철처럼 맺고 끊는 것이 분명합니다. 의리를 중요하게 여겨 내 사람이라고 생각하면 끝까지 지키고, 불의를 보면 참지 않습니다. 단호함이 지나치면 말이 날카롭게 들릴 수 있습니다.",
        strengths: ["빠르고 분명한 결단력", "한번 맺은 관계를 지키는 의리", "어려운 일 앞에서 강해지는 승부욕"],
        weaknesses: ["말투가 직설적이라 상처를 준다", "자기 방식만 옳다고 여기기 쉽다", "쉬는 법을 잘 모른다"],
        work: "위기 관리, 현장 지휘, 기술 분야처럼 결단과 실행이 필요한 일에서 빛납니다. 경쟁이 있는 환경에서 더 큰 힘을 냅니다.",
        love: "좋아하는 사람에게는 든든한 보호자가 됩니다. 애매한 관계를 싫어해 마음을 분명히 말하는 편입니다.",
        recharge: "땀 흘리는 운동, 혼자 하는 드라이브",
        jobs: "군인·경찰, 엔지니어, 외과의, 운동선수",
    },
    DayMaster {
        slug: "sin-geum",
        stem: "신",
        hanja: "辛",
        element: 3,
        yang: false,
        nature: "보석",
        title: "빛나는 보석",
        tagline: "작은 디테일까지 완벽하게 다듬는 감각파 완벽주의형",
        tags: ["섬세함", "미적감각", "자존감"],
        summary: "잘 세공된 보석처럼 깔끔하고 세련된 것을 좋아합니다. 기준이 높고 감각이 예민해 남들이 놓치는 디테일을 잡아냅니다. 자존심이 강해 상처받아도 티 내지 않고, 혼자 다듬은 뒤 더 빛나게 돌아옵니다.",
        strengths: ["디테일을 놓치지 않는 꼼꼼함", "뛰어난 미적 감각", "철저한 자기 관리"],
        weaknesses: ["완벽주의로 스스로를 몰아붙인다", "비판에 예민하다", "마음에 안 들면 바로 선을 긋는다"],
        work: "품질과 감각이 결과를 좌우하는 일에 맞습니다. 디자인, 편집, 분석, 전문 기술직에서 인정받습니다.",
        love: "취향이 확실해 아무나 만나지 않습니다. 대신 마음을 정하면 세심하게 아끼고, 자신도 소중하게 대해 주길 바랍니다.",
        recharge: "좋아하는 물건 구경, 스파·피부 관리",
        jobs: "디자이너, 편집자, 데이터 분석가, 패션·뷰티 분야",
    },
    DayMaster {
        slug: "im-su",
        stem: "임",
        hanja: "壬",
        element: 4,
        yang: true,
        nature: "바다",
        title: "넓은 바다",
        tagline: "큰 그림을 보고 흐름을 읽는 자유로운 전략가형",
        tags: ["통찰력", "포용", "자유"],
        summary: "모든 물이 모이는 바다처럼 생각의 폭이 넓고 다양한 사람을 받아들입니다. 상황 전체의 흐름을 읽는 눈이 있어 남들보다 한발 앞서 판단합니다. 얽매이는 것을 싫어해 규칙이 많은 곳에서는 답답함을 느낍니다.",
        strengths: ["큰 흐름을 읽는 통찰력", "다양한 사람을 품는 포용력", "막히면 돌아가는 유연한 전략"],
        weaknesses: ["마음이 자주 바뀌어 보인다", "속을 알 수 없다는 말을 듣는다", "구속을 싫어해 꾸준함이 약하다"],
        work: "기획, 전략, 무역, 여행처럼 넓게 보고 움직이는 일이 맞습니다. 정해진 틀보다 재량이 큰 자리에서 실력이 커집니다.",
        love: "자유로운 연애를 좋아하고 대화가 통하는 상대에게 끌립니다. 서로의 공간을 존중해 줄 때 가장 깊어집니다.",
        recharge: "바다 여행, 낯선 동네 탐험",
        jobs: "전략 기획자, 무역·물류, 여행 업계, 투자 분석가",
    },
    DayMaster {
        slug: "gye-su",
        stem: "계",
        hanja: "癸",
        element: 4,
        yang: false,
        nature: "빗물",
        title: "스며드는 빗물",
        tagline: "조용히 스며들어 마음을 움직이는 직감형 공감러",
        tags: ["직관", "공감", "상상력"],
        summary: "땅을 적시는 빗물처럼 조용하지만 깊이 스며듭니다. 직감이 뛰어나 말하지 않은 마음까지 알아채고, 상상력이 풍부해 남다른 아이디어를 냅니다. 감정에 쉽게 젖어 들어 다른 사람의 기분에 영향을 많이 받습니다.",
        strengths: ["숨은 마음을 읽는 직감", "풍부한 상상력과 아이디어", "부드럽게 설득하는 힘"],
        weaknesses: ["생각이 많아 결정을 미룬다", "기분에 따라 컨디션이 바뀐다", "혼자 끙끙 앓는다"],
        work: "상담, 연구, 콘텐츠 창작처럼 사람의 마음과 아이디어를 다루는 일에 맞습니다. 조용히 준비해 한 번에 보여 주는 방식이 강점입니다.",
        love: "상대의 감정에 깊이 공감하는 로맨티스트입니다. 사소한 말 한마디에도 마음이 흔들리니 안정감을 주는 사람과 잘 맞습니다.",
        recharge: "비 오는 날 음악, 반신욕, 일기 쓰기",
        jobs: "상담가, 작가·크리에이터, 연구원, 복지 분야",
    },
];

/// How the element someone shows now (quiz) relates to their day master.
#[derive(Serialize)]
pub struct Relation {
    pub key: &'static str,
    pub name: &'static str,
    pub text: &'static str,
}

pub const RELATIONS: [Relation; 5] = [
    Relation {
        key: "same",
        name: "본캐 모드",
        text: "타고난 기질과 지금의 모습이 같은 기운입니다. 내 장점을 그대로 쓰고 있어 자연스럽지만, 같은 기운만 쓰다 보면 한쪽으로 치우치기 쉽습니다. 부족한 오행을 생활 속에서 조금씩 채워 보세요.",
    },
    Relation {
        key: "charge",
        name: "충전 모드",
        text: "지금의 모습이 타고난 나를 키워 주는 기운입니다. 배우고 받아들이며 힘을 모으는 시기라, 서두르지 않아도 차곡차곡 성장합니다.",
    },
    Relation {
        key: "express",
        name: "표현 모드",
        text: "타고난 에너지를 밖으로 풀어내며 살고 있습니다. 재능과 아이디어가 드러나는 시기지만, 쓰는 만큼 쉬어 줘야 지치지 않습니다.",
    },
    Relation {
        key: "achieve",
        name: "성과 모드",
        text: "타고난 힘으로 일을 다루고 결과를 만들어 내는 모습입니다. 목표를 현실로 만드는 데 강하지만, 성과에만 매달리면 곁의 사람을 놓칠 수 있습니다.",
    },
    Relation {
        key: "discipline",
        name: "단련 모드",
        text: "지금의 모습이 타고난 기질을 다듬고 절제하는 쪽입니다. 책임과 규칙 속에서 단단해지는 중이지만, 너무 참기만 하면 본래의 나를 잃을 수 있습니다.",
    },
];

/// Relation of quiz element `shown` to day-master element `born`
/// (상생: 목→화→토→금→수→목, 상극: 목→토→수→화→금→목).
pub fn relation(born: usize, shown: usize) -> &'static Relation {
    let i = if shown == born {
        0
    } else if (shown + 1) % 5 == born {
        1
    } else if (born + 1) % 5 == shown {
        2
    } else if (born + 2) % 5 == shown {
        3
    } else {
        4
    };
    &RELATIONS[i]
}

pub fn day_master(slug: &str) -> Option<(usize, &'static DayMaster)> {
    DAY_MASTERS.iter().enumerate().find(|(_, d)| d.slug == slug)
}

pub fn element(slug: &str) -> Option<(usize, &'static Element)> {
    ELEMENTS.iter().enumerate().find(|(_, e)| e.slug == slug)
}

/// Headline for a quiz result: "생각이 깊은 큰 나무".
pub fn headline(dm: &DayMaster, shown: &Element) -> String {
    format!("{} {}", shown.modifier, dm.nature)
}

#[derive(Serialize)]
pub struct Match {
    pub kind: &'static str,
    pub text: &'static str,
    pub slug: &'static str,
    pub stem: &'static str,
    pub nature: &'static str,
    pub title: &'static str,
}

/// 궁합: 천간합 partner, the stem that feeds this one (정인), and the stem that
/// pushes it (편관).
pub fn matches(index: usize) -> [Match; 3] {
    let element = DAY_MASTERS[index].element;
    let yin = index % 2;
    let feeder = ((element + 4) % 5) * 2 + (1 - yin);
    let pusher = ((element + 3) % 5) * 2 + yin;
    let make = |kind, text, i: usize| {
        let d = &DAY_MASTERS[i];
        Match { kind, text, slug: d.slug, stem: d.stem, nature: d.nature, title: d.title }
    };
    [
        make("찰떡 궁합", "천간합. 성향은 달라도 서로 끌어당겨 부족한 점을 채워 주는 관계입니다.", (index + 5) % 10),
        make("편안한 궁합", "상대가 나를 북돋아 주는 상생 관계. 곁에 있으면 힘이 나고 마음이 놓입니다.", feeder),
        make("자극되는 궁합", "상대가 나를 다잡아 주는 관계. 부딪힐 때도 있지만 함께 있으면 성장합니다.", pusher),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relations_follow_the_cycles() {
        // 갑목(목) 일간 기준
        assert_eq!(relation(0, 0).key, "same");
        assert_eq!(relation(0, 4).key, "charge"); // 수생목
        assert_eq!(relation(0, 1).key, "express"); // 목생화
        assert_eq!(relation(0, 2).key, "achieve"); // 목극토
        assert_eq!(relation(0, 3).key, "discipline"); // 금극목
    }

    #[test]
    fn matches_are_traditional_pairs() {
        let m = matches(0); // 갑
        assert_eq!([m[0].stem, m[1].stem, m[2].stem], ["기", "계", "경"]);
        let m = matches(3); // 정
        assert_eq!([m[0].stem, m[1].stem, m[2].stem], ["임", "갑", "계"]);
        for i in 0..10 {
            let m = matches(i);
            assert!(m.iter().all(|x| x.slug != DAY_MASTERS[i].slug));
        }
    }
}

/// 십신 of the year's heavenly stem seen from a day master, for the
/// "새해 운세" section of each type page.
#[derive(Serialize)]
pub struct YearGod {
    pub name: &'static str,
    pub hanja: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    pub tip: &'static str,
}

/// In order 비견, 겁재, 식신, 상관, 편재, 정재, 편관, 정관, 편인, 정인.
const YEAR_GODS: [YearGod; 10] = [
    YearGod {
        name: "비견",
        hanja: "比肩",
        title: "나와 닮은 사람들이 모이는 해",
        text: "올해의 기운이 내 일간과 똑같은 글자라 자신감과 독립심이 커집니다. 뜻이 맞는 동료나 친구가 늘고, 혼자 밀어붙이던 일을 함께할 사람이 생기기 쉽습니다. 대신 고집이 세져 부딪힐 일도 늘어납니다.",
        tip: "동업·공동 투자는 몫과 역할을 글로 정해 두세요.",
    },
    YearGod {
        name: "겁재",
        hanja: "劫財",
        title: "경쟁 속에서 판이 커지는 해",
        text: "나와 같은 오행이지만 음양이 다른 기운이 들어와 경쟁심과 추진력이 강해집니다. 승부를 거는 일에서 성과가 나기 쉬운 반면, 돈이 들어오는 만큼 빠져나가기도 쉬운 흐름입니다.",
        tip: "보증과 충동 지출을 조심하고 목돈은 묶어 두세요.",
    },
    YearGod {
        name: "식신",
        hanja: "食神",
        title: "재능이 결과물로 나오는 해",
        text: "내가 낳는 기운이 들어와 표현력과 손재주가 살아납니다. 꾸준히 만들던 것이 작품이나 실적으로 나오고, 먹고 즐기는 복도 따라옵니다. 여유가 생기는 만큼 느슨해지지 않도록 리듬을 지키면 좋습니다.",
        tip: "미뤄 둔 취미나 부업을 하나 시작해 보세요.",
    },
    YearGod {
        name: "상관",
        hanja: "傷官",
        title: "틀을 깨고 말이 힘을 얻는 해",
        text: "내가 낳는 기운이 음양을 달리해 들어와 아이디어와 말솜씨가 날카로워집니다. 기존 방식을 바꾸자는 제안, 이직이나 새 프로젝트에서 존재감이 커집니다. 다만 윗사람이나 규칙과 부딪히기 쉬운 해입니다.",
        tip: "할 말은 하되, 문서와 SNS에서는 한 번 더 고르세요.",
    },
    YearGod {
        name: "편재",
        hanja: "偏財",
        title: "큰돈과 기회가 움직이는 해",
        text: "내가 다스리는 기운이 들어와 활동 범위가 넓어지고 돈의 흐름이 커집니다. 사람을 많이 만나고 새 시장에 나설수록 기회가 오지만, 크게 벌 수 있는 만큼 크게 잃을 수도 있는 기운입니다.",
        tip: "수익을 낸 뒤에는 일부를 반드시 안전 자산으로 옮기세요.",
    },
    YearGod {
        name: "정재",
        hanja: "正財",
        title: "차곡차곡 쌓이는 해",
        text: "내가 다스리는 기운이 음양을 달리해 들어와 성실한 만큼 보상이 돌아옵니다. 월급, 적금처럼 꾸준한 돈이 모이기 좋고, 생활과 관계도 안정을 찾습니다. 한 방보다 습관이 빛나는 해입니다.",
        tip: "자동이체 적금이나 연금저축으로 새는 돈을 막아 두세요.",
    },
    YearGod {
        name: "편관",
        hanja: "偏官",
        title: "시험대에 올라 단단해지는 해",
        text: "나를 누르는 기운이 같은 음양으로 들어와 책임과 압박이 커집니다. 어려운 일이 맡겨지지만, 버텨 내면 실력과 자리가 함께 올라갑니다. 무리하기 쉬우니 몸 관리가 운의 절반입니다.",
        tip: "건강검진을 미루지 말고, 큰 결정은 하루 묵혀서 하세요.",
    },
    YearGod {
        name: "정관",
        hanja: "正官",
        title: "인정받고 자리가 잡히는 해",
        text: "나를 다스리는 기운이 음양을 달리해 들어와 질서와 명예가 따릅니다. 승진, 합격, 계약처럼 공식적인 인정이 오기 좋고, 연애는 결혼처럼 관계가 정리되는 방향으로 흐르기 쉽습니다.",
        tip: "규칙과 약속을 지키는 것이 그대로 점수가 됩니다.",
    },
    YearGod {
        name: "편인",
        hanja: "偏印",
        title: "생각이 깊어지고 방향을 바꾸는 해",
        text: "나를 낳는 기운이 같은 음양으로 들어와 직관과 탐구심이 커집니다. 새 분야 공부, 자격증, 전공 전환처럼 방향을 트는 일에 좋은 흐름입니다. 혼자 생각이 많아져 실행이 늦어질 수 있습니다.",
        tip: "배운 것을 짧게라도 기록하고 남에게 설명해 보세요.",
    },
    YearGod {
        name: "정인",
        hanja: "正印",
        title: "도움과 배움이 들어오는 해",
        text: "나를 낳는 기운이 음양을 달리해 들어와 윗사람과 주변의 도움을 받기 쉽습니다. 공부, 시험, 문서 일에 운이 따르고 집이나 계약 같은 문서 운도 좋습니다. 받는 만큼 기대는 마음이 커지지 않게 균형을 잡으세요.",
        tip: "멘토를 찾고, 중요한 계약은 올해 안에 문서로 정리하세요.",
    },
];

/// Heavenly stem index (0 = 갑) of a year: 2027 → 3 (정).
pub fn year_stem(year: i32) -> usize {
    (year - 4).rem_euclid(10) as usize
}

/// 십신 of `stem` (0..10) seen from day master `dm` (0..10).
pub fn ten_god(dm: usize, stem: usize) -> &'static YearGod {
    let (de, se) = (dm / 2, stem / 2);
    let same_polarity = dm % 2 == stem % 2;
    // 0 same, 1 I generate, 2 I control, 3 controls me, 4 generates me.
    let rel = (se + 5 - de) % 5;
    &YEAR_GODS[rel * 2 + usize::from(!same_polarity)]
}

/// 60갑자 name of a year: 2027 → ("정미", "丁未").
pub fn year_ganji(year: i32) -> (String, String) {
    const STEMS: [(&str, &str); 10] = [
        ("갑", "甲"),
        ("을", "乙"),
        ("병", "丙"),
        ("정", "丁"),
        ("무", "戊"),
        ("기", "己"),
        ("경", "庚"),
        ("신", "辛"),
        ("임", "壬"),
        ("계", "癸"),
    ];
    const BRANCHES: [(&str, &str); 12] = [
        ("자", "子"),
        ("축", "丑"),
        ("인", "寅"),
        ("묘", "卯"),
        ("진", "辰"),
        ("사", "巳"),
        ("오", "午"),
        ("미", "未"),
        ("신", "申"),
        ("유", "酉"),
        ("술", "戌"),
        ("해", "亥"),
    ];
    let s = STEMS[year_stem(year)];
    let b = BRANCHES[(year - 4).rem_euclid(12) as usize];
    (format!("{}{}", s.0, b.0), format!("{}{}", s.1, b.1))
}

#[cfg(test)]
mod year_tests {
    use super::*;

    #[test]
    fn ten_gods_for_2027() {
        assert_eq!(year_ganji(2027), ("정미".to_string(), "丁未".to_string()));
        assert_eq!(year_ganji(2026).0, "병오");
        let s = year_stem(2027);
        let names: Vec<&str> = (0..10).map(|dm| ten_god(dm, s).name).collect();
        assert_eq!(names, ["상관", "식신", "겁재", "비견", "정인", "편인", "정관", "편관", "정재", "편재"]);
        // Every 십신 appears once over the ten day masters.
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 10);
    }
}
