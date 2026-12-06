---
name: new-tool-page
description: /projects/ 아래에 새 무료 웹 도구 페이지(계산기, 변환기, 게임 등)를 추가할 때 사용. 라우트, 핸들러, 템플릿, JS/CSS, 프로젝트 목록 카드, 사이트맵, 테스트, SEO까지 한 번에 처리.
---

# 새 도구 페이지 추가

인자로 도구 이름과 slug를 받습니다(예: `연봉 실수령액 계산기 salary-calculator`). slug가 없으면 영어 kebab-case로 정합니다.
아래에서 `<slug>`는 kebab-case, `<name>`은 snake_case입니다.

## 1. 검색 의도 정하기
- 사람들이 실제로 검색할 한국어 주 검색어 1개와 보조 검색어 2~4개를 정합니다. title, description, h1, 카드 `data-search`에 씁니다.
- 기존 도구와 겹치면 새 페이지 대신 기존 페이지 확장을 먼저 제안합니다.

## 2. 코드 (모두 `src/server` 아래)
1. `src/routes.rs`: `ROUTES`에 `("<name>", "projects/<slug>/")`를 `("project_detail", "projects/<project>")`보다 **위에** 추가.
   (`projects/` 고정 경로라서 사이트맵에 자동 포함됩니다.)
2. `src/handlers/projects.rs`: `static_template`의 match에 `"<name>" => "<slug>.html",` 추가(템플릿만 그리는 도구).
   서버 데이터가 필요하면 `handlers/mod.rs`에 이름을 연결하고 핸들러 함수를 따로 만듭니다.
3. `templates/<slug>.html`: `date-calculator.html` 구조를 따릅니다.
   - `title`: `<주 검색어> - <보조 검색어들>`
   - `meta`: description 80~120자
   - `structured_data`: `{{ webapp_jsonld("<주 검색어>", "<description>", "UtilitiesApplication") }}`
   - `page_head`: `{{ static('projects/css/<slug>.css') }}` 링크
   - `content`: `<h1>`(한국어 주 검색어), 한 줄 설명, 도구 UI(`<label>`, `<output aria-live="polite">`), "입력값은 저장되지 않습니다" 고지,
     사용법/FAQ 섹션(3~5개 질문), 관련 도구 링크 2~3개, 마지막에 `<script src="{{ static('projects/js/<slug>.js') }}"></script>`
4. `static/projects/js/<slug>.js`: IIFE + `"use strict"`, 바닐라 JS, 계산은 브라우저에서.
   핵심 동작 성공 시 `dataLayer.push({ event: "tool_use", tool: "<slug>", action: "..." })` (입력값은 넣지 않음).
5. `static/projects/css/<slug>.css`: 기존 CSS 변수 사용, 360px 폭 확인.
6. `src/catalog.rs`: 알맞은 `CATEGORIES` 분류에 `tool("<name>", "<제목>", "<요약>", "<검색 키워드>")` 추가(메뉴, /tools/ 목록, 홈,
   breadcrumb, 관련 도구, 푸터, 사이트 검색에 자동 반영). 많이 쓸 도구면 `popular(...)`, 새 도구면 `new(...)`로 감쌉니다.
   그리고 `templates/project_index.html`: 같은 카테고리 카드 근처에 `project-card` 추가(`{{ url('<name>') }}`),
   `data-category`와 `data-search`(한국어/영어 동의어) 채우기.

## 3. 테스트
- `tests/site.rs`가 `/projects/` 고정 경로 전체의 200 응답을 자동으로 확인합니다. 도구 고유 확인이 필요하면 `pages` 목록이나 개별 assert 추가.
- 계산 로직이 복잡하면 서버 쪽 검증은 없으므로 JS 로직을 작은 순수 함수로 나누고, 경계값(0, 음수, 빈 입력)을 직접 확인.
- `cd src/server && cargo fmt && cargo run -- check-templates && TEST_DATABASE_URL=... cargo test`

## 4. 마무리
- 커밋: `Add <tool name in English>` 형식, 영어 명령형.
- PR 본문에 새 URL(`https://unluckystrike.com/projects/<slug>/`)과 주 검색어를 적습니다.
