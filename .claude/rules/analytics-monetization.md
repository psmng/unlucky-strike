---
paths:
  - "src/server/templates/**"
---
# 분석과 수익화 규칙

## 현재 상태 (base.html 기준)
- Google AdSense: `ca-pub-9643916358036281`, 슬롯 `9805113227` 하나. `ads.txt` 있음.
- 광고 단위 마크업은 `main/templates/ad_unit.html` 하나뿐이고 `base.html`/홈이 include 합니다(2026-12 개편).
  자리: 본문 아래(`ad-content`), 사이드바 상단(`ad-side`, 300×250), 사이드바 고정(`ad-side-tall`, 300×600, 960px 이하 숨김),
  홈은 사이드바 상단 + 최신 글 아래, 블로그 글은 본문 바로 아래(`blog`).
  휴대폰과 세로 태블릿(960px 이하, 사이드바가 본문 아래로 내려가는 폭)에서 사용법(`.tool-guide`)이 있는 도구 페이지는 사이드바 상단 광고 대신 사용법 바로 앞(`ad-mobile-mid`, `mobile_mid`)에 광고를 둡니다(`ad_unit.html`의 `ad_mode`, 2026-12-17). 숨긴 광고는 요청하지 않습니다.
- 광고 단위 ID는 자리(`ad_place`)마다 환경변수로 바꿉니다(`config.rs`의 `AD_PLACEMENTS`): `ADSENSE_SLOT_CONTENT`, `ADSENSE_SLOT_SIDE`,
  `ADSENSE_SLOT_SIDE_TALL`, `ADSENSE_SLOT_BLOG`, `ADSENSE_SLOT_HOME_CONTENT`, `ADSENSE_SLOT_HOME_SIDE`, `ADSENSE_SLOT_MOBILE_MID`. 없으면 `ADSENSE_SLOT_DEFAULT`,
  그것도 없으면 `9805113227`. 새 광고 자리는 `AD_PLACEMENTS`에 추가하고 `{% with ad_class=..., ad_place=... %}`로 include 합니다.
- Google Tag Manager: `GTM-P82J5MW4`.
- 구 Universal Analytics(`UA-122725080-3`) gtag 코드는 2026-12-06 제거했습니다(UA는 수집 종료).
- GA4: `G-Q1ZMP076V4`, `base.html`에 gtag.js로 직접 연결(2026-12-06). GTM에 같은 ID의 GA4/Google 태그를
  추가하면 중복 집계되므로 넣지 않습니다. `dataLayer.push` 이벤트를 GA4로 보내려면 GTM에서 GA4 이벤트 태그를 사용합니다.

- 방문·검색·광고 분석: `sync_analytics` 작업(`src/jobs/analytics.rs`)이 GA4 Data API와 Search Console API에서 매일 받아
  `analytics_*` 테이블에 저장하고, 관리자 `/admin/analytics/`가 DB만 읽어 보여 줍니다. 환경변수 `GA4_PROPERTY_ID`,
  `GOOGLE_SERVICE_ACCOUNT_JSON`, (선택) `SEARCH_CONSOLE_SITE`. 설정 절차는 `docs/analytics-setup.md`.
  변경 효과(체류, RPM, 검색 CTR)는 이 대시보드로 전후를 비교합니다.

## 규칙
- 광고/분석 ID는 `base.html`에만 둡니다. 페이지마다 복사하지 않습니다.
- 광고 단위는 사용자가 도구를 쓰는 흐름을 가리지 않는 위치(결과 아래, 설명 사이)에 둡니다. 입력 폼 바로 위/사이에
  광고를 넣지 않습니다(실수 클릭은 AdSense 정책 위반 위험).
- 광고 수를 늘리는 변경은 CLS와 체류시간 지표를 함께 확인합니다.
- 핵심 사용자 행동에는 GTM `dataLayer` 이벤트를 보냅니다. 형식:
  `window.dataLayer = window.dataLayer || []; dataLayer.push({ event: "tool_use", tool: "<slug>", action: "<calculate|convert|download|share>" });`
  입력값 자체(개인정보, 금액, 생년월일 등)는 이벤트에 넣지 않습니다.
- 공유 링크, 결과 복사 버튼처럼 재방문/유입을 만드는 기능에도 이벤트를 붙입니다.
- 개인정보처리방침 페이지가 현재 없습니다(확인함). AdSense 정책상 필요하므로 `docs/growth-backlog.md` 우선순위 항목입니다.
