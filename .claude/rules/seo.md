---
paths:
  - "src/server/templates/**"
  - "src/server/src/handlers/sitemap.rs"
  - "src/server/src/routes.rs"
  - "src/server/src/catalog.rs"
---
# SEO 규칙

트래픽의 대부분은 검색(구글, 네이버)에서 올 것으로 가정합니다. 새 페이지나 URL 변경 시 아래를 확인합니다.

## 페이지마다
- [ ] 고유한 `<title>` (주 검색어를 앞에, 60자 이내)
- [ ] 고유한 `meta description` (검색 의도에 답하는 문장, 80~120자)
- [ ] `<h1>` 하나가 주 검색어를 포함
- [ ] 도구 아래에 짧은 설명/사용법/FAQ 텍스트(얇은 콘텐츠 방지, 롱테일 검색어 확보)
- [ ] 관련 도구로 가는 내부 링크 2~3개
- [ ] 사이트맵에 포함되는지 확인. `/sitemap.xml`은 색인 파일이고 실제 URL은 섹션별 `/sitemap-<section>.xml`에 있습니다(`sitemap.rs`의 `SECTIONS`). 새 종류의 템플릿 페이지를 대량으로 만들면 섹션을 따로 두어 Search Console에서 색인율을 따로 봅니다.
- [ ] `src/server/src/catalog.rs`에 도구 등록(메뉴, /tools/, breadcrumb JSON-LD, 관련 도구 링크 자동 생성)
- [ ] `catalog.rs` 검색 키워드에 한국어/영어 동의어(`/projects/` 목록과 검색도 catalog에서 자동 생성)

## URL
- kebab-case 영어 slug, 끝 슬래시. 한 번 공개한 URL은 바꾸지 않습니다. 바꿔야 하면 301 리다이렉트를 추가합니다.

## 사이트 전역 (base.html, robots.txt)
- `robots.txt`, `ads.txt`, `sitemap.xml`을 건드리는 변경은 PR 본문에 영향을 명시합니다.
- 사이트맵 URL은 매일 04시(KST) `sync_indexnow`가 IndexNow(Bing, 네이버)로 알립니다. 새 URL은 한 번, lastmod가 바뀐 URL은 최대 주 1회. 키 파일은 `/<INDEXNOW_KEY>.txt`(없으면 SECRET_KEY로 만든 키).
- 구조화 데이터(JSON-LD)를 넣을 때는 도구 페이지 `WebApplication`, 블로그 `BlogPosting`, FAQ가 있으면 `FAQPage`를 씁니다.
- 현재 사이트 전역의 알려진 SEO 문제는 `docs/growth-backlog.md` 참고.

## 확인 방법
- `cargo test`(통합 테스트가 `/projects/` 고정 경로의 200과 사이트맵 포함을 확인), 그리고 배포 후 Google Search Console / 네이버 서치어드바이저 (계정 연결 여부는 확인 필요).
