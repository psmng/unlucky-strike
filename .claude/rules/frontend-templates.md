---
paths:
  - "src/unluckystrike/**/templates/**"
  - "src/unluckystrike/**/static/**"
---
# 템플릿, JS, CSS 규칙

## 템플릿
- 모든 페이지는 `{% extends "base.html" %}`. 사용하는 블록: `title`, `meta`, `page_head`, `content`.
- `title`은 "주요 검색어 - 보조 검색어" 형태의 한국어(예: `날짜 계산기 - D-day, 근속일수, 만 나이`).
- `meta` 블록에 `<meta name="description">`을 반드시 넣습니다(한국어, 80~120자 권장).
- 페이지에 `<h2>` 제목 하나와 한두 문장의 설명을 둡니다(`base.html`이 사이트명을 담당).
- 템플릿 파일명은 전역에서 유일해야 합니다(앱 하위 폴더 없이 `templates/` 바로 아래에 두기 때문).

## JavaScript
- 바닐라 JS만 사용. 파일 하나 = 페이지 하나, `(function () { "use strict"; ... })();` IIFE.
- 스크립트는 `content` 블록 끝에서 `{% static 'projects/js/<slug>.js' %}`로 로드합니다.
- 계산은 브라우저에서 처리하고 사용자 입력을 서버로 보내지 않습니다(페이지에 "입력값은 저장되지 않습니다" 고지 유지).
- 숫자/날짜 표시는 `Intl.NumberFormat("ko-KR")`. 외부 CDN 라이브러리 추가는 성능 규칙을 먼저 확인합니다.
- `alert()`/`confirm()` 대신 페이지 내 `<output aria-live="polite">`로 결과를 표시합니다.

## CSS
- 공용 스타일은 `main/static/css/style.css`(Win95 풍 레트로 테마, CSS 변수 `--paper`, `--blue` 등). 새 색상보다 기존 변수를 씁니다.
- 페이지 전용 스타일은 `projects/static/projects/css/<slug>.css`로 분리하고 `page_head` 블록에서 로드합니다.
- 모바일 우선. 360px 폭에서 가로 스크롤이 생기지 않아야 합니다.

## 접근성
- 모든 입력에 `<label for>`. 섹션에는 `aria-label`. 장식용 아이콘은 `aria-hidden="true"`.
- 키보드만으로 모든 도구를 쓸 수 있어야 합니다.
