---
paths:
  - "src/server/src/**"
  - "src/server/migrations/**"
  - "src/server/tests/**"
---
# Rust 백엔드 규칙

- 라우트는 `src/routes.rs`의 `ROUTES` 한 곳에서 관리합니다. 이름은 snake_case(`date_calculator`), 경로는 kebab-case 끝 슬래시
  (`projects/date-calculator/`). 순서대로 매칭하므로 `projects/<project>` 캐치올보다 **위에** 고정 경로를 넣습니다.
  끝 슬래시가 빠진 요청은 Django의 APPEND_SLASH처럼 301로 보냅니다.
- 핸들러 연결은 `src/handlers/mod.rs`의 이름 매칭. 템플릿만 그리는 도구 페이지는 `handlers/projects.rs`의 `static_template`에 추가.
- `projects/`로 시작하고 인자가 없는 경로는 사이트맵에 자동 포함됩니다(`project_sitemap_routes`). 색인되면 안 되는 페이지는 `projects/api/` 아래에.
- 템플릿에는 `app::render(&state, &req, "<file>.html", ctx).await`로 그리고, 공통 값(canonical, 메뉴, 사용자, csrf)은 `base_context`가 채웁니다.
- DB: sqlx 런타임 쿼리(`sqlx::query`, `query_as`)에 `$1` 바인딩만 씁니다. 문자열에 값을 이어 붙이지 않습니다.
  목록은 JOIN이나 `ANY($1)` 한 번으로 묶어 N+1을 피합니다(라즈베리파이라 쿼리 비용이 큽니다).
- 스키마 변경은 `migrations/NNNN_<what>.sql` 새 파일로. 배포가 `unluckystrike migrate`를 자동 실행합니다. 적용된 파일은 고치지 않습니다.
- POST 폼은 `req.form()`(CSRF 확인 포함)을 씁니다. 관리 기능은 `handlers/admin.rs`의 리소스 정의에 필드를 추가합니다.
- 외부 API는 **스케줄러 작업만** 호출합니다. `jobs/`의 동기화 함수가 결과를 DB에 upsert하고, 핸들러는 DB만 읽습니다.
  핸들러·템플릿에서 외부 API를 직접 부르지 않습니다. 시계열은 `projects_macroobservation`(metric 접두어로 구분)에,
  구조가 있는 목록은 전용 테이블에 저장하고, 페이지에 마지막 수집 시각(`fetched_at`)과 출처를 표시합니다.
  처음 배포 때는 백필(과거 데이터 한 번에 수집), 이후에는 겹치는 기간만 다시 받아 upsert합니다.
- 외부 API 호출에는 `jobs::http_client()`(타임아웃 설정됨)와 `jobs::get_json`/`request_text`(4xx 본문이 필요하면 `request`; 일시 오류 5xx·429·408·연결 실패·중간에 끊긴 응답을 2·4·8초 간격으로 최대 4회 시도, 그 밖의 4xx는 바로 실패)를 쓰고, 실패는 로그와 화면 상태(데이터 없음/마지막 수집 시각)로 드러냅니다. 가짜 데이터로 대체하지 않습니다.
- 비밀값은 `config.rs`에서 환경변수로 읽고 코드·로그·에러 메시지에 출력하지 않습니다. 새 변수는 PR 본문에 이름만 적습니다.
- 주기 작업은 `jobs/`에 함수로 만들고 `jobs/scheduler.rs`의 `JOBS`(이름·한국어 설명·분류), `SCHEDULE`(UTC 시각), `run_job`에 등록합니다.
  실패 재시도(10분, 30분, 이후 1시간), 시간 제한(기본 60분, `time_limit`), 동시 실행 제한(3개), 중복 실행 방지(`jobs/lock.rs`의 DB 잠금), 패닉 처리, 재시작 뒤 보충은
  스케줄러와 `run_recorded`가 맡으므로 작업 안에서 따로 만들지 않습니다. 대신 작업은 **언제 끊겨도 다시 돌리면 되게** 만듭니다(트랜잭션 단위 저장, upsert).
  실행을 건너뛰거나 못 끝냈으면 `Ok`가 아니라 오류를 돌려줍니다(`Ok`는 성공으로 기록되어 보충 대상에서 빠짐).
  시리즈마다 한 번씩 호출하는 작업은 `jobs::Outage`로 출처가 죽었을 때 일찍 멈춥니다.
  `JOBS`에 있으면 `sync-*` 수동 명령과 관리자 `/admin/system/jobs/`에 자동으로 나옵니다(`main.rs` USAGE 설명 한 줄은 직접 추가).
- 대량으로 다시 읽는 표는 `apt_trade::diff`처럼 바뀐 행만 씁니다. 여러 행 저장은 `UNNEST` 한 문장이나 트랜잭션 하나로 합니다(커밋마다 SD 카드 동기화가 일어남).
- 패닉 대신 `anyhow::Result`/`AppError`로 돌려 500 페이지가 나오게 합니다.
- 요청 경로(핸들러, `base_context`, 템플릿 함수)에서 `Regex::new` 등 비싼 준비 작업을 매번 하지 않습니다. `LazyLock` static으로 한 번만 만듭니다.
  라즈베리파이에서는 이런 작은 낭비가 페이지당 1초가 됩니다(2026-12 `routes::reverse` 사례: 페이지 1~3초 → 수십 ms).

- 하루 한두 번 스케줄러가 바꾸는 데이터를 수천 행 읽거나 큰 표를 집계하는 페이지는 `util::TtlCache`(키: 오늘 날짜 등, 5~10분)로
  결과를 메모리에 둡니다(징크스 연구소, 금융 홈, 실거래가 허브). 요청마다 다시 읽으면 파이에서 페이지당 수십~수백 ms입니다.
- 시군구 코드 접두어 조건은 `LIKE '11%'` 대신 `BETWEEN '11000' AND '11999'`. 운영 DB는 en_US 정렬이라 LIKE가 인덱스를 못 씁니다.
- DB 풀은 `connect_as(config, DbRole::..)`: 웹은 문장당 15초, 스케줄러는 10분·work_mem 32MB 제한이 걸립니다.
  웹 요청에서 15초 넘는 쿼리는 버그로 보고 고칩니다.
- 운영 바이너리는 musl 정적 빌드라 `main.rs`에서 mimalloc을 전역 할당기로 씁니다(musl 기본 malloc은 3~7배 느림). 빼지 마세요.
- 비밀번호 해시(PBKDF2)는 `auth::verify_password_async`/`make_password_async`로만(블로킹 스레드, 한 번에 하나).

## 테스트
- 순수 로직(파서, 날짜, 라우트)은 모듈 안 `#[cfg(test)]` 단위 테스트. 외부 네트워크 호출 금지(응답 JSON 문자열로 파서만 검증).
- 페이지/폼은 `tests/site.rs` 통합 테스트(`TEST_DATABASE_URL` 필요, 없으면 건너뜀)에 경로와 확인 내용을 추가합니다.
- 스케줄러 잠금·기록·보충과 실거래가 부분 저장은 `tests/scheduler.rs`(같은 `TEST_DATABASE_URL`).
- 실행: `cd src/server && cargo fmt && cargo test` (+ `cargo run -- check-templates`).
