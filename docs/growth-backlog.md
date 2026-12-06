# 성장 백로그 (SEO, 성능, 수익화)

2026-12-06 코드 리뷰로 확인한 항목입니다. "확인함"은 저장소 코드로 확인한 사실, "확인 필요"는 외부 콘솔이나
운영 서버에서 확인해야 하는 추정입니다. 처리하면 이 파일에서 지우거나 체크합니다.

## P0: 트래픽/수익을 직접 막고 있는 것
- [ ] **robots.txt가 구글, 네이버(Yeti), 다음을 제외한 모든 크롤러를 차단** (확인함, `src/server/templates/robots.txt`).
      Bing(Bingbot)과 그 결과를 쓰는 서비스, AdSense 외 광고 크롤러 등이 막혀 있습니다. 의도된 것인지 Jo 확인 후
      `User-Agent: *` 허용 + 민감 경로만 Disallow로 바꾸는 것을 권장.
- [ ] **개인정보처리방침 페이지 없음** (확인함). AdSense와 GA 사용 시 필요. `home` 앱에 `/privacy/` 추가 + 푸터 링크.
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
- [ ] 도구 페이지 본문 설명이 짧음. 사용법/FAQ 섹션으로 롱테일 검색어 확보.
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
