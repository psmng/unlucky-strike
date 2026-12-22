---
paths:
  - "src/server/templates/**"
  - "src/server/static/**"
---
# 템플릿, JS, CSS 규칙

## 템플릿
- 모든 페이지는 `{% extends "base.html" %}`. 사용하는 블록: `title`, `meta`, `page_head`, `content`.
- `title`은 "주요 검색어 - 보조 검색어" 형태의 한국어(예: `날짜 계산기 - D-day, 근속일수, 만 나이`).
- `meta` 블록에 `<meta name="description">`을 반드시 넣습니다(한국어, 80~120자 권장).
- 페이지에 `<h1>` 제목 하나(한국어 주 검색어)와 한두 문장의 설명을 둡니다. 로고는 링크일 뿐 h1이 아닙니다.
- `base.html`이 헤더(로고, 통합 검색, 분류 메뉴), breadcrumb, 사이드바(광고, 관련 도구), 본문 아래 광고, 푸터를 그립니다.
  메뉴·breadcrumb·관련 도구는 `src/server/src/catalog.rs`에서 옵니다. 사이드바를 빼려면 `{% block sidebar %}{% endblock %}`,
  본문 아래 광고를 빼려면 `{% block content_ad %}{% endblock %}`. 홈처럼 레이아웃 전체를 바꿀 때는 `layout` 블록.
- 템플릿 파일명은 전역에서 유일해야 합니다(앱 하위 폴더 없이 `templates/` 바로 아래에 두기 때문).

- CSS/JS는 `{{ static('...') }}`만 씁니다. `static()`이 파일 내용 해시를 `?v=`로 붙이므로 손으로 `?v=`를 적지 않습니다(테스트가 막음).
- 큰 금액(원) 입력칸은 `_won_hint.html`의 `won_hint("<input id>")`를 `<input>` 바로 뒤에, `won_hint_js()`를 페이지에 한 번 넣어
  "3억 5,000만 원"처럼 읽어 줍니다.

## JavaScript
- 바닐라 JS만 사용. 파일 하나 = 페이지 하나, `(function () { "use strict"; ... })();` IIFE.
- 스크립트는 `content` 블록 끝에서 `{{ static('projects/js/<slug>.js') }}`로 로드합니다.
- 계산은 브라우저에서 처리하고 사용자 입력을 서버로 보내지 않습니다(페이지에 "입력값은 저장되지 않습니다" 고지 유지).
- 숫자/날짜 표시는 `Intl.NumberFormat("ko-KR")`. 외부 CDN 라이브러리 추가는 성능 규칙을 먼저 확인합니다.
- `alert()`/`confirm()` 대신 페이지 내 `<output aria-live="polite">`로 결과를 표시합니다.

## CSS
- 공용 스타일은 `static/css/style.css`(클래식 포털 테마: 흰 바탕, 1px 회색 선, 포인트 색 `--accent` #a4161a 하나,
  그림자·둥근 모서리·웹폰트 없음). 새 색상보다 기존 변수(`--text`, `--line`, `--soft`, `--head`, `--accent`)를 씁니다.
- 공용 박스는 `.box` + `<h2>` 머리, 링크 목록은 `.box > ul`, 도구 목록은 `.tool-list`, 표는 `.data-table`.
- 페이지 전용 스타일은 `static/projects/css/<slug>.css`로 분리하고 `page_head` 블록에서 로드합니다.
- 모바일 우선. 360px 폭에서 가로 스크롤이 생기지 않아야 합니다.

## 접근성
- 모든 입력에 `<label for>`. 섹션에는 `aria-label`. 장식용 아이콘은 `aria-hidden="true"`.
- 키보드만으로 모든 도구를 쓸 수 있어야 합니다.
- 넓은 표는 `<div class="table-scroll">`로 감쌉니다. 표가 넘칠 때만 `static/js/scroll-focus.js`(모든 페이지)가 키보드 초점과 이름을 붙이므로
  `tabindex`를 직접 넣지 않습니다.
