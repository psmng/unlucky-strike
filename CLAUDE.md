# CLAUDE.md

Unlucky Strike(https://unluckystrike.com)는 블로그, 갤러리, 그리고 무료 웹 도구(계산기, 변환기, 게임, 금융 대시보드)를
제공하는 서버 렌더링 Rust 웹 서비스입니다(2026-12 Django에서 전환, URL·화면·DB 테이블은 그대로).
목표는 **도구 페이지로 검색 트래픽을 모으고 AdSense로 수익화**하는 것입니다.
모든 변경은 "트래픽(SEO/성능)이나 수익(광고/체류)에 도움이 되는가, 최소한 해치지 않는가"를 기준으로 판단합니다.

## 스택

- Rust(edition 2024) 단일 바이너리 `unluckystrike`: axum 0.8, minijinja(Jinja/Django 호환 템플릿), sqlx(PostgreSQL),
  reqwest(native-tls, OpenSSL 내장), tokio
- 운영: 라즈베리파이 4, 64비트 Raspberry Pi OS(2026-12-10부터). GitHub Actions가 `aarch64-unknown-linux-musl`로 크로스 빌드해 서버에 복사
  (배포 스크립트는 파이의 Docker가 `arm64`가 아니면 멈춤). 배포 경로는 `/J-Framework/unlucky-strike`.
  Docker Compose v2(`docker compose`만 사용, 파이의 옛 `docker-compose` 1.x는 제거됨; web, scheduler, db, nginx, certbot, backup: 매일 04:30 KST pg_dump, `docs/backup.md`). Nginx가 `/static/`, `/media/`를 직접 서빙
- DB: PostgreSQL 19. 테이블 이름과 스키마는 Django 시절과 같음(`auth_user`, `blog_post`, `projects_etf` ...)
- 프론트: 서버 템플릿 + 페이지별 바닐라 JS(IIFE, `"use strict"`) + 페이지별 CSS. 번들러, npm, 프레임워크 없음
- 관리자: `/admin/` (자체 구현, Django 계정/비밀번호 해시 그대로 사용), 본문 편집기 TinyMCE(`static/vendor/tinymce`, 로컬 서빙)
- 서버 상태: 관리자 `/admin/system/`(`handlers/system.rs`, `sysinfo.rs`). 스케줄러가 5분마다 `server_metric`에 호스트 상태를,
  작업마다 `scheduler_job_status`(최신)와 `scheduler_job_run`(60일 이력)에 결과를 기록(`jobs/monitor.rs`).
  스케줄 작업 화면 `/admin/system/jobs/`(`handlers/jobs.rs`)는 `jobs/scheduler.rs`의 `JOBS` 등록부를 따라 자동으로 늘어남. 작업별 화면의 "지금 실행"은 `scheduler_job_request`에 요청만 남기고 스케줄러가 10초마다 가져가 실행(웹은 작업을 직접 돌리지 않음). 공개 서버 상태 페이지는 없음(호스트 정보 비공개)
  서버 문제 Discord 알림은 `jobs/alerts.rs`(스케줄러가 5분마다 점검, 열린 알림은 `server_alert`, 웹훅 `DISCORD_SERVER_WEBHOOK_URL` 또는 `DISCORD_WEBHOOK_URL`)
  새 댓글·관리자 로그인 알림은 웹이 `admin_notice`에 행만 남기고 스케줄러가 모아서 같은 웹훅으로 보냄(`jobs/notices.rs`). 로그인 이력은 `admin_login_event`, 화면 `/admin/logins/`(`handlers/logins.rs`)
- 외부 연동: OpenDART, 한국은행 ECOS(한국은행이 만든 통계만. 다른 기관이 작성한 표(매매기준율·주가·소비자물가)는 상업적 이용에 작성기관 승인이 필요해 쓰지 않음), 한국수출입은행 환율(`KOREAEXIM_API_KEY`), 미국 원 기관(BLS 물가·고용, BEA PCE `BEA_API_KEY`, 재무부 국채 금리, 뉴욕 연준 정책금리, 연준 FOMC 성명·H.10 달러지수, EIA 유가·가스 `EIA_API_KEY`; `jobs/agencies.rs`, `jobs/us_feeds.rs`. FRED는 약관이 상업적 이용과 DB 저장을 막아 쓰지 않음), 국제결제은행 BIS 통계(실질실효환율·정책금리·집값·가계부채, 출처와 "공식 번역 아님" 표기 필요)와 미국 CFTC 선물 포지션(`jobs/world.rs`, 키 없음), 금융감독원 금융상품 한눈에(finlife), 공공데이터포털(청약홈·국토부 실거래가·법정동코드·금융투자협회 예탁금/신용잔고·KRX 금 시세·금융위원회 지수시세·관세청 주간 환율, `DATA_GO_KR_API_KEY`), 동행복권(로또 당첨번호, 공개 API가 없어 결과 페이지가 쓰는 JSON을 `jobs/lotto.rs`가 주 3회 조회), GitHub 릴리스(incoming 페이지의 버전·변경 내역·다운로드, `jobs/releases.rs`, 키 없음), Discord 웹훅, Google AdSense, GA4(`G-Q1ZMP076V4`), GTM,
  GA4 Data API·Search Console API(서비스 계정, 관리자 `/admin/analytics/` 대시보드용, 설정은 `docs/analytics-setup.md`)

## 구조

```
src/
  docker-compose.yml / docker-compose.dev.yml / nginx/ / certbot/ / backup.sh
  unluckystrike/.env.*         # 운영/개발 환경변수 파일(gitignore됨, 읽거나 출력 금지)
  server/                      # Rust 프로젝트 (cargo 명령은 여기서)
    src/main.rs                # CLI: serve, migrate, scheduler, sync-*, create-user, set-password, check-templates
    src/routes.rs              # 모든 URL (Django urls.py와 같은 순서/이름), resolve/reverse
    src/catalog.rs             # 도구 목록: 메뉴, /tools/, 홈, breadcrumb, 관련 도구, 푸터, 사이트 검색
    src/app.rs                 # 요청 처리, 공통 컨텍스트(canonical 등), CSRF, 응답 헬퍼
    src/templates.rs           # 템플릿 환경, url()/static()/JSON-LD 함수, date 등 필터
    src/handlers/              # home, blog, gallery, projects, finance, sitemap, admin
    src/jobs/                  # OpenDART/ECOS/미국 기관/finlife 동기화, Discord 알림, 스케줄러(scheduler.rs의 SCHEDULE)
    migrations/                # sqlx 마이그레이션 (배포 때 자동 실행)
    templates/                 # 모든 템플릿 (한 폴더, admin/ 하위만 예외)
    static/                    # css, images, projects/{css,js}/<slug>.*, vendor/tinymce
    tests/site.rs              # Postgres로 전체 사이트를 도는 통합 테스트
    tests/scheduler.rs         # 스케줄러 통합 테스트 (잠금, 실행 기록, 보충, 실거래가 저장)
```

- 도구 페이지 정적 파일은 `static/projects/{css,js}/<slug>.{css,js}` 규칙을 따릅니다.

## 자주 쓰는 명령

`src/server`에서 실행:

```sh
cargo test                                   # 단위 테스트 (DB 불필요)
TEST_DATABASE_URL=postgres://user@localhost/us_test cargo test   # 통합 테스트 포함 (그 DB의 public 스키마를 지우고 다시 만듦)
cargo fmt --check
cargo run -- check-templates                 # 모든 템플릿 문법 확인
DATABASE_URL=postgres://... DEBUG=1 cargo run -- serve       # 로컬 실행 (DEBUG면 /static, /media도 직접 서빙)
cargo zigbuild --release --target aarch64-unknown-linux-musl   # 라즈베리파이용 빌드 (zig + cargo-zigbuild)
```

DB 연결은 `DATABASE_URL`, 없으면 Django 때와 같은 `SQL_USER/SQL_PASSWORD/SQL_HOST/SQL_PORT/SQL_DATABASE`로 만듭니다.
도커 개발 스택(`src`에서): `docker compose -f docker-compose.dev.yml up --build`.

## 브랜치와 배포 (중요)

- 작업은 `develop`(또는 기능 브랜치 → `develop`)에서 하고, `develop` → `master` PR을 머지하면
  `.github/workflows/deploy.yml`이 **라즈베리파이 운영 서버에 바로 배포**합니다
  (ARM 크로스 빌드 → git pull, `backup.sh`로 pg_dump → 바이너리 복사 → 이미지 빌드 → `migrate` → `up -d`).
- 그래서 `master` 머지는 곧 운영 반영입니다. `.github/workflows/ci.yml`(fmt, 테스트, 템플릿 확인)이 PR마다 돕니다.
- 마이그레이션은 배포가 자동 실행합니다. 스키마를 바꾸는 PR은 본문에 무엇이 바뀌는지와 되돌리는 방법을 적습니다.

## 작업 규칙

- 사용자 대면 문구는 한국어, 코드/식별자/커밋 메시지는 영어.
- 새 기능에는 테스트를 추가합니다. 최소한 URL이 200을 반환하는지와 사이트맵 포함 여부를 확인합니다
  (`tests/site.rs`, `/projects/` 고정 경로는 자동으로 200·사이트맵 확인됨).
- **외부 API 데이터는 스케줄러 작업(`src/jobs/`)이 DB에 모아 두고, 페이지는 DB만 읽습니다.** 요청마다 외부 API를 호출하지 않습니다
  (라즈베리파이 자원과 API 호출 한도 보호, 외부 장애가 페이지 장애로 번지지 않게).
- 외부 API 키가 없거나 실패하면 가짜 데이터로 채우지 말고 그 상태를 화면에 표시합니다(기존 DART/ECOS 코드 원칙).
- 금융 데이터에는 출처와 "투자 권유 아님" 고지를 유지합니다.
- 비밀값은 `.env.*`(gitignore됨)에만 둡니다. `.env*` 파일을 읽거나 출력하지 마세요.
- 하지 말 것: 이미 적용된 `migrations/*.sql` 수정·삭제(새 파일로 추가), `docker compose down -v`, `master` 직접 푸시.

세부 규칙은 `.claude/rules/`에 있으며 관련 파일을 다룰 때 자동으로 적용됩니다.

- `git-workflow.md` 커밋/PR 규칙
- `rust-backend.md` 라우트, 핸들러, DB, 외부 API, 테스트
- `frontend-templates.md` 템플릿, JS, CSS, 접근성
- `seo.md` 메타 태그, 사이트맵, robots, 구조화 데이터
- `performance.md` Core Web Vitals, 정적 파일, 라즈베리파이 자원
- `analytics-monetization.md` GTM/GA4, AdSense, 이벤트 측정

새 도구 페이지를 추가할 때는 `/new-tool-page` 스킬을 사용하세요.
현재 확인된 SEO/수익화 개선 과제는 `docs/growth-backlog.md`에 정리되어 있습니다.
