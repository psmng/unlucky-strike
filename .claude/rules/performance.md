---
paths:
  - "src/unluckystrike/**/templates/**"
  - "src/unluckystrike/**/static/**"
  - "src/nginx/**"
---
# 성능 규칙

운영 서버는 라즈베리파이(ARM32v7)입니다. CPU, 메모리, 디스크 I/O가 모두 작으므로 서버 작업은 최소화하고
가능한 한 브라우저에서 처리합니다. Core Web Vitals(LCP, INP, CLS)는 검색 순위와 광고 수익 모두에 영향을 줍니다.

- 도구 로직은 클라이언트 JS로. 서버 뷰는 템플릿 렌더링만 하도록 유지합니다.
- 무거운 라이브러리(PDF, 이미지 처리 등)는 해당 페이지에서만, 가능하면 사용자가 기능을 실행할 때 지연 로드합니다.
- `<script>`는 `content` 끝 또는 `defer`. `<head>`에서 렌더링을 막는 스크립트를 추가하지 않습니다.
- 이미지: `width`/`height` 명시(CLS 방지), 첫 화면 아래 이미지는 `loading="lazy"`, 가능하면 WebP.
- 광고 슬롯은 고정 최소 높이를 주어 광고 로드 시 레이아웃이 밀리지 않게 합니다.
- 외부 API 응답은 캐시하고, 페이지 요청 중 외부 API를 동기 호출하지 않도록 합니다(스케줄러에서 수집 → DB 조회 패턴).
- 정적 파일은 Nginx가 서빙합니다. 캐시 헤더나 압축(gzip) 변경은 `src/nginx/`에서 하고 PR에 운영 rebuild 필요를 적습니다.
- 측정: Chrome Lighthouse(모바일) 또는 PageSpeed Insights. 큰 UI 변경 PR에는 전후 점수를 적으면 좋습니다.
