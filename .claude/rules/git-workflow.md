# Git, 커밋, PR 규칙

## 브랜치
- 기본 흐름: 작업 브랜치(또는 `develop`) → `develop` → `master` PR.
- `master` 머지 = 운영 배포(`.github/workflows/deploy.yml`). `master`에 직접 푸시하지 않습니다.
- `develop` → `master` PR은 사람(Jo)이 직접 머지합니다. Claude는 머지하지 않습니다.

## 커밋 메시지 (기존 히스토리 스타일)
- 영어, 명령형, 대문자로 시작, 마침표 없음, 50자 안팎. 예: `Add date calculator project`, `Parse Korean DART schedule dates`.
- 접두어(feat:, fix:) 쓰지 않음. 한 커밋에는 한 가지 변경만.

## PR
- 제목은 커밋 스타일과 같게. 본문은 1~3문장으로 무엇을, 왜 바꿨는지(기존 PR 스타일).
- 아래 항목이 해당되면 본문에 꼭 적습니다.
  - 스키마 변경 → 새 `migrations/*.sql` 파일과 무엇이 바뀌는지 (배포가 `migrate`를 자동 실행)
  - 새 환경변수 → 변수 이름과 `.env.prod`에 추가해야 한다는 안내 (값은 절대 적지 않음)
  - 새 scheduler 작업, Nginx/Compose/Dockerfile 변경 → 배포 워크플로가 처리하는지, 수동 작업이 필요한지
  - 새 공개 페이지 → URL, 사이트맵 포함 여부
- 머지 전 확인(`src/server`): `cargo fmt --check`, `cargo test`(가능하면 `TEST_DATABASE_URL` 포함), `cargo run -- check-templates`. PR마다 CI(`ci.yml`)도 같은 것을 돌립니다.
