---
paths:
  - "src/unluckystrike/**/*.py"
---
# Django 백엔드 규칙

- 앱 경계를 지킵니다: 블로그는 `blog`, 도구·금융은 `projects`, 정적 소개 페이지는 `home`. 공용 설정과 사이트맵은 `main`.
- 단순 페이지 뷰는 기존처럼 함수형 `render(request, '<slug>.html')`. API는 DRF `APIView`.
- URL 이름은 snake_case(`date_calculator`), 경로는 kebab-case 끝 슬래시(`date-calculator/`).
- `projects/urls.py`의 `'<project>'` 캐치올 패턴보다 **위에** 새 고정 경로를 추가합니다. 아래에 두면 가로채입니다.
- 인자 없는 이름 있는 `projects` 경로는 `ProjectViewSitemap`에 자동 포함됩니다. 색인되면 안 되는 페이지는
  `api/` 아래에 두거나 `_is_indexable_project_pattern`을 수정합니다.
- 외부 API 호출: `requests`에 timeout을 반드시 지정하고, 성공 응답은 `django.core.cache`로 캐시합니다
  (`projects/dart.py` 참고). 실패 시 예외를 화면 상태로 바꾸고 가짜 데이터로 대체하지 않습니다.
- 비밀값은 `settings.py`에서 `os.environ.get(..., '').strip()`으로 읽고, 코드·로그·에러 메시지에 출력하지 않습니다.
- 주기 작업은 management command로 만들고 `src/cron.d/unlucky-strike` + `projects/cron_runner.py`로 등록합니다.
- 모델 변경 시 마이그레이션을 같은 커밋에 포함하고, 기존 마이그레이션은 수정·삭제하지 않습니다.
- N+1을 피하세요: 목록 뷰에서 FK 접근은 `select_related`/`prefetch_related` (라즈베리파이라 DB 쿼리 비용이 큽니다).

## 테스트
- `django.test.TestCase`, `reverse()`로 URL을 만들고 외부 호출은 `unittest.mock.patch`로 막습니다. 실제 네트워크 호출 금지.
- 새 페이지는 `test_separate_puzzle_pages_are_available`의 목록과 사이트맵 테스트에 추가합니다.
- 실행: `cd src/unluckystrike && python manage.py test` (SQLite 폴백, 도커 불필요).
