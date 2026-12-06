# CLAUDE.md

Unlucky Strike(https://unluckystrike.com)는 블로그, 갤러리, 그리고 무료 웹 도구(계산기, 변환기, 게임, 금융 대시보드)를
제공하는 서버 렌더링 Django 모놀리스입니다. 목표는 **도구 페이지로 검색 트래픽을 모으고 AdSense로 수익화**하는 것입니다.
모든 변경은 "트래픽(SEO/성능)이나 수익(광고/체류)에 도움이 되는가, 최소한 해치지 않는가"를 기준으로 판단합니다.

## 스택

- Python 3.12(Docker, ARM32v7 라즈베리파이), Django 6.1, DRF + drf-yasg, django-ckeditor, Pillow
- DB: 운영/개발 Compose는 PostgreSQL 19, 환경변수가 없으면 SQLite로 폴백
- 프론트: Django 템플릿 + 페이지별 바닐라 JS(IIFE, `"use strict"`) + 페이지별 CSS. 번들러, npm, 프레임워크 없음
- 운영: Docker Compose(web, db, nginx, certbot, scheduler) / Gunicorn / Nginx가 `/static/`, `/media/` 직접 서빙
- 외부 연동: OpenDART, 한국은행 ECOS, FRED, Discord 웹훅, Google AdSense, GTM

## 구조

```
src/
  docker-compose.yml / docker-compose.dev.yml / Dockerfile / nginx/ / certbot/
  cron.d/unlucky-strike        # scheduler 컨테이너 cron (매일 18:00 UTC = 03:00 KST)
  unluckystrike/               # Django 프로젝트 루트 (manage.py 위치)
    main/      settings, root urls, sitemaps.py, context_processors, base.html, robots.txt, ads.txt
    home/      About, Contact 등 정적 페이지
    blog/      Post/Category, CKEditor, 댓글
    gallery/   갤러리, 사진, 태그, 좋아요
    projects/  도구 페이지, ETF/배당, 금융 대시보드, 매크로 알림, management commands
```

- 템플릿은 앱별 `templates/` 바로 아래에 둡니다(앱 이름 하위 폴더 없음). 파일명이 전역으로 겹치지 않게 주의하세요.
- 도구 페이지 정적 파일은 `projects/static/projects/{css,js}/<slug>.{css,js}` 규칙을 따릅니다.

## 자주 쓰는 명령

로컬(도커 없이, SQLite 폴백). `src/unluckystrike`에서 실행:

```sh
pip install "Django>=6.1,<6.2" django-ckeditor djangorestframework requests drf-yasg pillow
python manage.py test                 # 전체 테스트 (약 1초)
python manage.py test projects        # 앱 단위
python manage.py makemigrations --check --dry-run   # 누락된 마이그레이션 확인
python manage.py check
```

도커 개발 스택(`src`에서): `docker compose -f docker-compose.dev.yml up --build`,
명령은 `docker compose -f docker-compose.dev.yml exec web python ./unluckystrike/manage.py <cmd>`.

## 브랜치와 배포 (중요)

- 작업은 `develop`(또는 기능 브랜치 → `develop`)에서 하고, `develop` → `master` PR을 머지하면
  `.github/workflows/deploy.yml`이 **라즈베리파이 운영 서버에 바로 배포**합니다(git pull, backup.sh, collectstatic, restart).
- 그래서 `master` 머지는 곧 운영 반영입니다. 머지 전에 테스트와 `makemigrations --check`를 통과시키세요.
- 배포 스크립트는 `migrate`를 실행하지 않습니다. 모델을 바꾼 PR은 본문에 "운영에서 migrate 필요"를 명시하세요.
- CI 테스트 워크플로는 아직 없습니다. 로컬 테스트가 유일한 안전망입니다.

## 작업 규칙

- 사용자 대면 문구는 한국어, 코드/식별자/커밋 메시지는 영어.
- 새 기능에는 테스트를 추가합니다. 최소한 URL이 200을 반환하는지와 사이트맵 포함 여부를 확인합니다
  (`projects/tests.py`의 기존 패턴 참고).
- 외부 API 키가 없거나 실패하면 가짜 데이터로 채우지 말고 그 상태를 화면에 표시합니다(기존 DART/ECOS 코드 원칙).
- 금융 데이터에는 출처와 "투자 권유 아님" 고지를 유지합니다.
- 비밀값은 `.env.*`(gitignore됨)에만 둡니다. `.env*` 파일을 읽거나 출력하지 마세요.
- 하지 말 것: 기존 마이그레이션 삭제, `docker compose down -v`, `src/unluckystrike/init.sh` 실행, `master` 직접 푸시.

세부 규칙은 `.claude/rules/`에 있으며 관련 파일을 다룰 때 자동으로 적용됩니다.

- `git-workflow.md` 커밋/PR 규칙
- `django-backend.md` 모델, 뷰, URL, 테스트
- `frontend-templates.md` 템플릿, JS, CSS, 접근성
- `seo.md` 메타 태그, 사이트맵, robots, 구조화 데이터
- `performance.md` Core Web Vitals, 정적 파일, 라즈베리파이 자원
- `analytics-monetization.md` GTM/GA4, AdSense, 이벤트 측정

새 도구 페이지를 추가할 때는 `/new-tool-page` 스킬을 사용하세요.
현재 확인된 SEO/수익화 개선 과제는 `docs/growth-backlog.md`에 정리되어 있습니다.
