# 성장 백로그 (SEO, 성능, 수익화)

2026-12-06 코드 리뷰로 확인한 항목입니다. "확인함"은 저장소 코드로 확인한 사실, "확인 필요"는 외부 콘솔이나
운영 서버에서 확인해야 하는 추정입니다. 처리하면 이 파일에서 지우거나 체크합니다.

## P0: 트래픽/수익을 직접 막고 있는 것
- [ ] **robots.txt가 구글, 네이버(Yeti), 다음을 제외한 모든 크롤러를 차단** (확인함, `src/server/templates/robots.txt`).
      Bing(Bingbot)과 그 결과를 쓰는 서비스, AdSense 외 광고 크롤러 등이 막혀 있습니다. 의도된 것인지 Jo 확인 후
      `User-Agent: *` 허용 + 민감 경로만 Disallow로 바꾸는 것을 권장.
- [ ] **개인정보처리방침 페이지 없음** (확인함). AdSense와 GA 사용 시 필요. `home` 앱에 `/privacy/` 추가 + 푸터 링크.
- [ ] **AdSense 자리별 광고 단위**: 코드는 준비됨(`ADSENSE_SLOT_*` 환경변수, 2026-12-06). Jo가 AdSense에서 단위를 만들어 `.env.prod`에 넣으면 자리별 수익 확인 가능.
- [ ] **AdSense `<ins>` 광고 단위가 `<head>` 안에 있음** (확인함, `base.html`). `<head>` 안의 `<ins>`는 유효하지 않은
      HTML이라 광고가 정상 노출되지 않을 가능성이 큼. 본문 영역으로 옮기고, 페이지 유형별 광고 위치를 설계.
- [x] **Universal Analytics(`UA-122725080-3`) 코드 잔존** (확인함). UA는 수집 종료. GA4가 GTM에 연결되어 있는지
      확인 필요, 없으면 GA4 속성을 만들어 GTM으로 연결하고 UA gtag 코드는 제거.
      → UA 코드 제거, GA4 `G-Q1ZMP076V4`를 `base.html` gtag로 연결(2026-12-06).

## P1: SEO 기본기
- [x] `<html lang="ko">` 없음, `LANGUAGE_CODE = 'en-us'` (확인함). 콘텐츠가 한국어이므로 `ko`로.
- [x] `<link rel="canonical">` 없음 (확인함). `request.build_absolute_uri`로 전역 추가. `/about` 처럼 끝 슬래시 없는 경로 혼재 주의.
- [x] Open Graph가 전 페이지 동일(`og:title` 고정, `og:url`이 스킴 없는 `www.unluckystrike.com`) (확인함).
      `og:title`/`og:description`을 `title`/`meta` 블록에서 받도록 바꾸고 `og:url`은 절대 URL로.
      → 고정 og:title/description 제거(`<title>`/meta description으로 폴백), og:url·og:image 절대 URL. 페이지별 og:title은 추후.
- [x] 구조화 데이터(JSON-LD) 없음 (확인함). 도구 페이지 `WebApplication`, 블로그 `BlogPosting`.
- [x] 도구 페이지 본문 설명이 짧음. → 주요 도구 10개에 사용법·FAQ(`_tool_guide.html`, FAQPage JSON-LD) 추가(2026-12-06).
      → 게임 4종·퍼즐 아케이드·정규식 테스터에도 추가, 로또·웹캠은 새 주소로 재작성(옛 주소 301)(2026-12-06). 모든 공개 도구에 있음.
- [x] `/projects/exchange-rate`가 예제 차트(가짜 데이터)를 보여 줌. → 22개 통화 환율표 `/projects/exchange-rate/`와
      통화별 페이지 `/projects/exchange-rate/<usd|jpy|...>/`(ECOS 일별, 계산기·1년 차트·금액별 환산표)로 교체, 옛 주소 301(2026-12-06).
- [ ] 네비게이션의 GitHub 링크가 `JoHyukJun/unlucky-strike`를 가리킴 (확인함). 현재 저장소는 `psmng/unlucky-strike`. 의도 확인 필요.
- [ ] Google Search Console, 네이버 서치어드바이저 등록과 사이트맵 제출 여부 (확인 필요).

## P1: 성능
- [x] Nginx에 gzip, 정적 파일 `Cache-Control`/`expires` 설정 없음 (확인함, `src/nginx/nginx.conf`).
- [ ] 정적 파일 캐시 무효화(파일명 해시) 없음. 지금은 CSS/JS 1일, 이미지 30일 캐시. `static()` 함수에 `?v=<파일 해시>` 붙이기 검토(캐시 헤더와 함께).
- [ ] 모바일 Lighthouse 기준선 측정 (확인 필요).

## P2: 안정성/보안
- [x] CI 테스트 워크플로 없음. → `.github/workflows/ci.yml` (fmt, cargo test + Postgres 통합 테스트, 템플릿 확인) 추가(Rust 전환, 2026-12-06).
- [x] 배포 스크립트가 `migrate`를 실행하지 않음. → Rust 전환 후 배포가 `unluckystrike migrate`를 자동 실행, 배포 전 pg_dump 백업.
- [ ] `SECRET_KEY` 기본값 `dev` (Rust 서버는 운영에서 설정 안 되어 있으면 경고 로그). 운영 `.env.prod`에 있는지 확인 필요. `DEBUG` 기본값은 0으로 바뀜.
- [ ] `docker-compose.dev.yml`에 DB 비밀번호가 평문 커밋됨 (확인함). 운영과 같은 값이면 교체 필요.
- [x] 앱이 static/media를 직접 서빙. → Rust 서버는 `DEBUG`(또는 `SERVE_FILES=1`)일 때만 서빙, 운영은 Nginx.

## 금융 허브 로드맵 (2026-12-06)

네이버 월간 검색량(키자드): 환율 1,400만, 엔화환율 550만, 달러환율 290만, 엔화 280만, 미국환율 145만, 일본환율 124만,
베트남환율 56만, 환율조회 40만, 호주환율 38만, 태국환율 24만, 필리핀환율 12만 / 공모주 3.8만, 공모주일정 4천, 기준금리는 수치 미미.
→ 환율이 압도적. 통화별·금액별 롱테일("1000엔 얼마", "베트남 환율")을 노리는 색인 페이지가 핵심.

- [x] 1단계: 통화별 환율 페이지 22종 + 환율 계산기, ECOS 하루 3회 수집(첫 실행 2년 백필), 사이트맵 lastmod.
- [x] 2단계: 금액별 페이지 `/projects/exchange-rate/<code>/<amount>/`("1만엔 얼마", 통화별 `amounts` 목록만, 약 140개)와
      환전 수수료(현찰 살 때/팔 때, 우대율) 계산기(2026-12-06). 남은 것: 여행 통화 가이드 블로그 글.
- [x] 3단계(공모주): `/projects/ipo/` 청약 일정표와 종목별 페이지 `/projects/ipo/<corp_code>/`(증권신고서의 공모가·주식 수·인수인·
      자금 용도·구주 매출, 청약 증거금 계산기). 청약이 끝난 종목도 보관(2026-12-06, 마이그레이션 0002).
- [ ] 남은 것: 청약 경쟁률·상장일(거래소 자료 필요), 공시 회사별 페이지(상위 종목만).
- [x] 4단계(일부): 금융 허브 첫 화면을 촘촘한 대시보드로 개편(주요 환율, 금리·원자재 전일 대비, 공모주·배당 일정 표,
      공시 20건 표+시장 구분, 금융 계산기 바로가기), 준비 중 카드 제거(2026-12-06).
- [x] 금리 페이지 `/projects/interest-rates/`(기준·CD·국고채·회사채 일별, 수익률 곡선, 은행 예금·대출 금리 월별), ECOS `sync_interest_rates`(2026-12-06).
- [x] 5단계(2026-12-06): 예금·적금·주담대·전세대출·신용대출 금리 비교 5개 페이지(금감원 '금융상품 한눈에' API,
      `projects_finproduct`, `sync_financial_products` 매일 03시, `FINLIFE_API_KEY` 필요), 코스피·코스닥 지수 페이지
      (ECOS 802Y001, 외국인 순매수·거래대금), 국제유가 페이지(FRED·EIA, 리터당 원화), 홈 환율·지수 위젯.
      대시보드 공시도 요청마다 OpenDART를 부르지 않고 `sync_disclosures`(07~20시 매시)로 DB에 저장.
      검색량: 코스피 988만, 금시세 499만, 금값시세 339만, 나스닥 211만, 비트코인시세 152만, 국제유가 121만, 적금추천 3만, 정기예금금리비교 2.7만.
- [ ] 남은 것: 은행별 페이지("OO은행 예금 금리"), 금시세(KRX 금시장 공공데이터는 공공누리 4유형이라 상업 이용 불가, 다른 출처 필요),
      비트코인 시세(거래소 API 이용약관 확인 필요), 해외 지수(FRED의 S&P·나스닥은 저작권 표시 조건 확인 필요).
- 원칙: 페이지는 DB만 읽고 외부 API는 스케줄러만 호출(파이 보호, CLAUDE.md 규칙). 트래픽이 커지면 Nginx `proxy_cache` 5분 검토.

## 콘텐츠 기회 (검색 수요, 2026-12-06 조사)

네이버 월간 검색량(키자드 표시값, PC+모바일 합): 글자수세기 약 99만, 퍼센트계산기 약 60만, 대출계산기 약 30만,
맞춤법검사기 약 720만, 중도상환수수료 약 4,800. 나머지 키워드는 확인 필요(네이버 키워드 도구 로그인 필요).

새 도구 후보 (수요 큰 순 추정)
- [x] 연봉 실수령액 계산기 `/projects/salary-calculator/` (2026-12-06). **매년 갱신**: 1월 4대보험 요율, 7월 국민연금 기준소득월액
      상·하한, 간이세액표 개정 시 `salary-calculator.js`의 TABLE·RATES. 2027 고용보험 인상안(0.9%→1.0%)은 법 개정되면 반영.
- [x] 예금·적금 이자 계산기 `/projects/savings-calculator/` (2026-12-06).
- [x] 퇴직금 계산기 `/projects/severance-calculator/` (2026-12-06).
- [x] 주휴수당 계산기 `/projects/hourly-wage-calculator/` (2026-12-06). **매년 8월** 다음 해 최저임금을 `MINIMUM_WAGE`와 연도 선택에 추가.
- [x] 평수 계산기 `/projects/pyeong-calculator/`, 만 나이 계산기 `/projects/age-calculator/` (2026-12-06).
- [x] 중도상환수수료 계산기 `/projects/prepayment-fee-calculator/` (2026-12-06). 대출 이자 계산기에서 링크.
- [x] 부가세 계산기 `/projects/vat-calculator/` (2026-12-06). 간이과세 기준(1억 400만 원)·업종별 부가가치율이 바뀌면 갱신.
- [x] 로또 번호 생성기 `/projects/lotto-number-generator/`(당첨금 실수령액 포함), 웹캠 테스트 `/projects/webcam-test/`(마이크 포함).
- [x] 연말정산 계산기 `/projects/year-end-tax-calculator/` (2026년 귀속, 2026-12-06). **매년 11~12월** 다음 귀속 연도 공제 기준(카드 한도, 자녀세액공제, 월세 한도 등) 반영.
- [x] 전월세 전환율 계산기 `/projects/rent-conversion-calculator/` (2026-12-06). **기준금리가 바뀌면** 기본값 3.25% 갱신.
- [x] 실업급여 계산기 `/projects/unemployment-benefit-calculator/` (2026-12-06). **매년 8월** 다음 해 최저임금(하한액), 상한액 시행령 개정 시 `YEARS` 갱신.
      2027년은 하한 68,480원 > 현행 상한 68,100원이라 하한액 지급. 상한을 하한의 103%로 연동하는 개편안·주 6일 지급안은 법령 개정되면 반영.
- [x] 연봉 실수령액 표 `/projects/salary-calculator/table/`와 연봉별 페이지 `/projects/salary-calculator/<만원>/`(1,800만~1억 100만 단위,
      2억까지 1,000만 단위, 2.5억·3억, 95쪽). 계산은 `src/salary.rs`(간이세액표는 JS 파일에서 읽음, 요율은 JS `RATES`와 같이 갱신).
- [x] 취득세 계산기 `/projects/acquisition-tax-calculator/`, 부동산 중개수수료 계산기 `/projects/brokerage-fee-calculator/` (2026-12-06).
      다주택 중과·생애최초 감면(2028년 말까지)·중개보수 요율이 바뀌면 갱신.
- [ ] 후보(2026-12 조사, 네이버 월간): 양도세 계산기(양도세+양도소득세 약 5만, 규칙 복잡), "시급계산기" 14.8만(주휴수당 계산기 제목·기능 확장),
      자동차세 연납(1월 시즌), 자동차 취득세(약 6.6천). 청약가점 계산기는 1.5천으로 작음.
- 맞춤법 검사기는 수요가 가장 크지만 사전·엔진이 필요해 보류.

블로그 주제 (도구로 내부 링크)
- [ ] 원리금균등 vs 원금균등 vs 만기일시, 1억 30년 예시 비교 → 대출 이자 계산기
- [ ] 자소서 글자수 기준 정리(공백 포함/바이트/줄바꿈) → 글자수 세기
- [ ] 전용면적·공급면적·평형 차이, 59㎡·84㎡는 몇 평 → 단위 변환기
- [ ] 만 나이 통일법 이후 달라진 것과 연 나이를 쓰는 법률 → 날짜 계산기
- [ ] 올해 4대보험 요율과 월급별 공제액 표 → (연봉 실수령액 계산기)
- [ ] 사진 용량 1MB 이하로 줄이는 법(관공서·지원서 첨부) → 이미지 압축
