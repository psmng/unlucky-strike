# DB 백업

## 파이에서 만드는 백업

| 파일 | 언제 | 누가 | 보관 |
|---|---|---|---|
| `src/backups/daily-YYYYMMDD-HHMMSS.sql.gz` | 매일 04:30 KST | `backup` 컨테이너 (`src/sh/daily-backup.sh`) | 14일 |
| `src/backups/db-YYYYMMDD-HHMMSS.sql.gz` | 배포할 때마다 | `src/backup.sh` (deploy.yml) | 최근 3개 |

- `backup` 컨테이너는 db와 같은 `postgres:19` 이미지라 `pg_dump` 버전이 서버와 맞습니다. 배포(`docker compose up -d`)가 자동으로 띄웁니다.
- 파이가 04:30에 꺼져 있었으면 다음에 켜질 때 24시간 안의 백업이 없는지 보고 바로 한 번 만듭니다.
- 크기: 아파트 실거래가를 처음부터(매매 2006년, 전월세 2011년) 모으면 일일 백업 하나가 약 700MB, 배포 백업(빨리 끝나도록 `gzip -1`)이
  약 1GB가 됩니다(2026-12 합성 데이터로 잰 값). 파이에 합쳐 약 13GB, Mac에 60일치 약 42GB입니다.
- 배포 백업은 배포가 DB를 망가뜨렸을 때 바로 전 상태로 돌아가는 용도입니다. 3개면 수정 배포를 두 번 더 해도 망가지기 전 백업이 남고,
  그보다 오래된 시점은 일일 백업을 씁니다. 배포 백업이 실패하면 배포가 멈추고 기존 백업은 지우지 않습니다.
- 상태는 관리자 `/admin/system/`의 "DB 백업"에 나옵니다. `daily-*` 파일이 이틀 넘게 새로 생기지 않으면 경고가 뜹니다(배포 백업은 세지 않음).
- 로그: 서버의 `src`에서 `docker compose logs --tail 20 backup`.

## Mac으로 복사 (SD 카드 고장 대비)

Mac의 launchd가 매일 09:30, 13:30, 21:30에 파이의 `daily-*.sql.gz`를 rsync로 받아 옵니다(이미 받은 파일은 건너뜀).
Mac에는 60일치를 보관합니다. Mac이 잠자는 동안 놓친 실행은 깨어날 때 돌고, 꺼져 있던 날은 다음 실행에서 한꺼번에 받습니다.

### 설치 (한 번만, 약 3분)

Mac의 터미널에서 저장소 폴더로 가서 실행합니다.

```sh
sh src/sh/install-backup-pull-mac.sh
```

물어보는 값:

- **Pi ssh address**: 파이에 ssh로 접속하는 주소, 예: `pi@192.168.0.10` (집 밖에서도 받으려면 외부 주소)
- **Pi ssh port**: 보통 `22`
- **Backup folder on the Pi**: 파이의 저장소 경로 + `/src/backups`, 예: `/J-Framework/unlucky-strike/src/backups`
- **Folder on this Mac**: 기본 `~/Backups/unluckystrike`
- **Days to keep**: 기본 60

ssh가 비밀번호를 묻는 상태면 스크립트가 키를 만들고 `ssh-copy-id`로 파이에 등록합니다(파이 비밀번호를 한 번 입력).
마지막에 한 번 실행해서 `ok: N dumps, newest daily-...`가 나오면 끝입니다.

- 설정 파일: `~/.config/unluckystrike/backup.env` (다시 설치하면 바꿀 수 있음)
- 로그: `~/Library/Logs/unluckystrike-backup.log`
- 지금 바로 실행: `launchctl kickstart gui/$(id -u)/com.unluckystrike.pull-backups`
- 제거: `launchctl bootout gui/$(id -u)/com.unluckystrike.pull-backups && rm ~/Library/LaunchAgents/com.unluckystrike.pull-backups.plist`

## 복구

파이에서(`src` 폴더), 백업 파일을 `src/backups`에 둔 뒤:

```sh
docker compose stop web scheduler
gunzip -c backups/daily-20261208-193000.sql.gz \
  | docker compose exec -T db sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB"'
docker compose start web scheduler
```

덤프는 `--no-owner` 일반 SQL입니다. 기존 테이블이 있는 DB에 그대로 부으면 충돌하므로,
전체 복구는 빈 DB(새 볼륨 또는 `DROP SCHEMA public CASCADE; CREATE SCHEMA public;` 후)에 붓습니다.
