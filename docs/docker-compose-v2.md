# 파이를 Docker Compose v2로 옮기기 (2026-12)

배포는 지금까지 Debian 패키지의 옛 `docker-compose` 1.25(파이썬판)로 돌았습니다.
1.x는 2023년에 지원이 끝났고 `version` 줄이 꼭 있어야 해서, Docker 공식 저장소의
최신 엔진과 Compose v2(`docker compose`)로 옮깁니다.

- 파이는 32비트 Raspberry Pi OS(bullseye, armhf)입니다. Docker는 32비트용 패키지를
  **Docker Engine 28.x까지만** 냅니다(29부터 중단). 그래서 "최신"은 28.x + 최신 Compose v2 + buildx입니다.
- DB와 사진은 도커 볼륨(`src_postgres_data_v19_migration`, `src_media_volume`)에 있고,
  패키지를 바꿔도 `/var/lib/docker`는 그대로 남습니다. 볼륨 이름도 v1, v2가 같습니다(프로젝트 이름 `src`).
- 바뀌는 것: 컨테이너 이름 `src_web_1` → `src-web-1`. 서비스끼리는 이름(`web`, `db`, `nginx`)으로
  찾으므로 영향 없습니다.
- 사이트가 멈추는 시간: 2단계부터 5단계까지(보통 5~10분). 밤 늦게 하는 게 좋습니다.

**순서: 아래 1~5단계를 파이에서 먼저 끝낸 뒤 PR(배포를 `docker compose`로 바꾸는 PR)을 머지합니다.**
PR을 먼저 머지하면 배포가 옛 설치에서 v2로 돌아 컨테이너가 계획 없이 바뀝니다.

## 0. 지금 상태 확인 (기록해 두기)

```sh
cd ~/Desktop/deploy/unlucky-strike/src
grep -E 'PRETTY_NAME|VERSION_CODENAME' /etc/os-release   # bullseye 예상
dpkg --print-architecture                                # armhf 예상
docker version --format 'engine {{.Server.Version}}'
docker compose version; docker-compose version --short
dpkg -l | grep -E 'docker|containerd|runc' | awk '{print $2, $3}'
docker ps -a --format '{{.Names}}\t{{.Status}}'          # 이 compose 밖의 컨테이너가 있는지
df -h /                                                  # 여유 공간 2GB 이상
```

armhf + bullseye(또는 bookworm)가 아니면 여기서 멈추고 결과를 알려 주세요.

## 1. DB 백업 (사이트는 계속 돌아감)

```sh
sh backup.sh                       # backups/db-날짜.sql.gz 생성
ls -lh backups | tail -3           # 크기가 0이 아닌지 확인
```

맥에서 한 부 가져가 두기:

```sh
scp johyukjun@<파이주소>:~/Desktop/deploy/unlucky-strike/src/backups/db-*.sql.gz ~/Downloads/
```

## 2. 옛 compose로 컨테이너 내리기 (여기부터 사이트 중단)

```sh
docker-compose down                # 절대 -v 붙이지 않기(볼륨 = DB가 지워짐)
docker volume ls | grep src_       # postgres_data_v19_migration, media_volume이 남아 있어야 함
```

## 3. Docker 공식 저장소로 업그레이드

옛 패키지 제거(데이터는 남음. `purge`나 `rm -rf /var/lib/docker`는 하지 않기):

```sh
for pkg in docker.io docker-doc docker-compose podman-docker containerd runc; do sudo apt-get remove -y $pkg; done
```

저장소 추가와 설치(Docker 문서 "Install Docker Engine on Raspberry Pi OS (32-bit / armhf)" 그대로):

```sh
sudo apt-get update
sudo apt-get install -y ca-certificates curl
sudo install -m 0755 -d /etc/apt/keyrings
sudo curl -fsSL https://download.docker.com/linux/raspbian/gpg -o /etc/apt/keyrings/docker.asc
sudo chmod a+r /etc/apt/keyrings/docker.asc
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/raspbian $(. /etc/os-release && echo "$VERSION_CODENAME") stable" \
  | sudo tee /etc/apt/sources.list.d/docker.list > /dev/null
sudo apt-get update
sudo apt-get install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
```

이미 `docker-ce`가 깔려 있었다면 마지막 줄이 최신으로 올려 줍니다.

## 4. 확인

```sh
docker version --format 'engine {{.Server.Version}}'   # 28.x
docker compose version                                  # v2.x 또는 그 이상
docker buildx version
command -v docker-compose || echo "옛 docker-compose 제거됨"
docker volume ls | grep src_                            # 2단계와 같은 볼륨
```

`docker` 명령에 권한 오류가 나면 `sudo usermod -aG docker $USER` 후 다시 로그인합니다.

## 5. v2로 다시 띄우기

```sh
cd ~/Desktop/deploy/unlucky-strike/src
docker compose build web nginx
docker compose up -d               # --remove-orphans 쓰지 않기
docker compose ps                  # src-web-1, src-db-1 ... 모두 running
docker compose logs --tail 50 web nginx
```

PR을 머지하기 전까지 `version is obsolete` 경고가 한 번 더 보이는 건 정상입니다.
사이트, `/admin/system/`(작업 상태, 백업 목록)가 열리면 끝입니다.

## 6. PR 머지

이제 PR을 머지합니다. 배포가 `docker compose`로 돌고 성공으로 끝나는지 Actions에서 확인합니다.
배포 스크립트는 `set -e`라 중간 단계가 실패하면 실패로 표시됩니다.
남은 옛 이미지 정리(선택): `docker image rm src_nginx`.

## 되돌리기

- **5단계에서 v2로 안 뜰 때**: 사이트를 먼저 살리려면 Docker 패키지는 그대로 두고 오류 메시지를 알려 주세요.
  급하면 옛 방식으로: `sudo apt-get remove -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin`
  → 0단계에서 적어 둔 패키지 다시 설치(예: `sudo apt-get install -y docker.io docker-compose`) → `docker-compose up -d`.
  볼륨은 그대로라 데이터는 돌아옵니다. 이때는 PR을 머지하지 않습니다.
- **DB 데이터가 이상할 때**: 1단계 백업으로 `docs/backup.md`의 "복구"를 따릅니다.
- **PR 머지 뒤 배포가 실패할 때**: PR을 되돌리는(revert) PR을 머지하지 말고 먼저 알려 주세요.
  옛 `docker-compose`는 지워졌으므로 되돌리면 배포가 더 확실히 실패합니다.

## 나중에 (선택)

bullseye는 지원이 끝났고 Docker 29부터 32비트 패키지가 없습니다. 오래 쓰려면 64비트 Raspberry Pi OS
(bookworm 이상)로 새로 설치하고 배포 빌드를 arm64로 바꾸는 작업이 필요합니다. 순서는 `docs/pi-os-reinstall.md`에 있습니다.
