# 파이 SD 카드 교체 + 64비트 OS 새로 설치 (2026-12)

라즈베리파이 4(4GB) 운영 서버의 SD 카드를 새 128GB 카드로 바꾸면서 OS를 새로 설치하고,
운영 스택(웹, 스케줄러, DB, 사진, 인증서, 백업)을 그대로 옮기는 순서입니다.

## 요약

- **새 OS: Raspberry Pi OS Lite (64-bit)**, Debian 13 trixie 기반(2026-12 기준 최신). 데스크톱이 필요 없으니 Lite.
  - 지금 OS는 32비트 bullseye(지원 종료)라 Docker 28.x가 마지막입니다. 64비트에서는 Docker 공식 Debian 저장소의
    최신 Docker(29 이상)와 Compose v2를 그대로 씁니다.
- **Compose v2 전환(PR 230)은 이미 끝났습니다**(2026-12-10 배포 성공). 새 OS에서는 처음부터 v2로 띄우므로 따로 할 일이 없습니다.
- **배포**: 교체 동안은 32/64비트 겸용(PR 231)이었고, 2026-12-10 교체를 마친 뒤 **aarch64만 빌드**하도록 바꿨습니다(PR 233).
  그래서 지금은 옛 32비트 카드로 되돌리면 배포가 실패합니다(아래 "되돌리기").
- **배포 경로를 `/J-Framework/unlucky-strike`로 옮깁니다**(지금은 `~/Desktop/deploy/unlucky-strike`). Lite에는 Desktop 폴더가 없고,
  사용자 홈과 상관없는 고정 경로가 찾기 쉽습니다. 옛 카드에 같은 경로의 링크를 먼저 만들어 두므로 GitHub Secret을 미리 바꿔도
  옛 카드와 새 카드 모두 배포가 됩니다(C단계).
- **DB는 파일(볼륨)을 복사하지 않고 덤프 → 복원**합니다. PostgreSQL 데이터 파일은 32비트와 64비트 사이에 호환되지 않습니다.
- **옛 SD 카드는 건드리지 않고 보관**합니다. 문제가 생기면 옛 카드를 다시 꽂으면 교체 직전 상태로 돌아갑니다.
- 사이트가 멈추는 시간: 4단계부터 8단계까지, 보통 **1시간 안팎**. 밤 늦게 하는 게 좋습니다
  (03:00 동기화, 04:30 백업은 놓쳐도 스케줄러가 다시 켜질 때 따라잡습니다).

경로와 이름(아래 명령에 그대로 씀):

| 항목 | 값 |
|---|---|
| 사용자 | `johyukjun` |
| 저장소(옛 카드) | `~/Desktop/deploy/unlucky-strike` (C단계부터 `/J-Framework/unlucky-strike` 링크로도 접근) |
| 저장소(새 카드) | `/J-Framework/unlucky-strike` (GitHub Secret `UNLUCKYSTRIKE_PATH`) |
| Compose 프로젝트 | `src` (compose 파일이 있는 폴더 이름이라 경로를 옮겨도 그대로), 볼륨 `src_postgres_data_v19_migration`, `src_media_volume` |
| 비밀 파일 | `src/unluckystrike/.env.prod`, `.env.prod.db`, `.env.route53` (내용을 출력하지 말 것) |
| 인증서 | `src/data/certbot/conf` (root 소유, 심볼릭 링크 포함) |
| 백업 | `src/backups/` (매일 `daily-*`, 배포마다 `db-*`) |

`<파이주소>`는 파이의 IP 또는 주소, `<포트>`는 ssh 포트(GitHub Secret `UNLUCKYSTRIKE_PORT`)로 바꿔 읽으세요.

---

## 미리 할 일 (사이트 멈추지 않음)

### A. 전원 어댑터 먼저 교체

전압 부족 경고가 계속 뜨고 있습니다. 전압이 모자라면 SD 카드가 깨지기 쉬워서, 새 카드도 같은 일을 겪습니다.
공식 5.1V 3A USB-C 어댑터로 바꾸고 확인합니다.

```sh
vcgencmd get_throttled     # throttled=0x0 이면 정상. 0x50005 같은 값이면 전압 부족
```

### B. 새 카드

- 128GB, A2(또는 A1) 등급, 가능하면 "Endurance/High Endurance" 계열(서버처럼 계속 쓰는 용도).
- 더 오래 가려면 USB SSD 부팅이 가장 좋습니다(아래 "참고"). 이번엔 SD로 해도 순서는 같습니다.

### C. 배포 경로를 `/J-Framework`로 바꾸기

옛 파이에서 새 경로를 지금 폴더로 가리키는 링크를 만듭니다(파일은 옮기지 않음).

```sh
sudo mkdir -p /J-Framework
sudo chown "$USER": /J-Framework
ln -s ~/Desktop/deploy/unlucky-strike /J-Framework/unlucky-strike
ls /J-Framework/unlucky-strike/src/docker-compose.yml     # 보이면 됨
```

- GitHub → [Settings → Secrets and variables → Actions](https://github.com/psmng/unlucky-strike/settings/secrets/actions)에서
  `UNLUCKYSTRIKE_PATH`를 `/J-Framework/unlucky-strike`로 바꿉니다. 다음 배포(D단계)가 이 경로로 돌면 확인 끝입니다.
  첫 배포 때 web, nginx, certbot, backup 컨테이너가 새 경로 기준으로 한 번 다시 만들어지는데 정상입니다(볼륨과 데이터는 그대로).
- Mac 백업 받기 설정도 새 경로로 바꿉니다. Mac의 저장소 폴더에서 `sh src/sh/install-backup-pull-mac.sh`를 다시 실행하고
  "Backup folder on the Pi"에 `/J-Framework/unlucky-strike/src/backups`를 넣습니다(나머지는 엔터).
- F단계 기록에서 crontab이나 다른 스크립트가 옛 경로를 쓰고 있으면 새 경로로 바꿉니다.

### D. PR 머지

"Build the Pi binary for 32-bit and 64-bit OS" PR을 머지해 둡니다(지금 32비트 파이에서는 armv7을 그대로 씁니다).
배포가 성공하는지 Actions에서 확인합니다.

### E. 새 카드에 OS 굽기 (Mac에서, 파이 필요 없음)

Mac에 [Raspberry Pi Imager](https://www.raspberrypi.com/software/) 최신 버전을 설치하고 새 카드를 꽂습니다.

1. 장치: **Raspberry Pi 4**
2. OS: Raspberry Pi OS (other) → **Raspberry Pi OS Lite (64-bit)**
3. 저장소: 새 128GB 카드 (다른 디스크를 고르지 않게 용량 확인)
4. OS 설정(Customisation):
   - 호스트 이름: 지금 파이와 같게(F단계 `hostname` 결과)
   - 사용자 `johyukjun`, 비밀번호는 **지금과 같게**(다르게 하면 GitHub Secret `UNLUCKYSTRIKE_PASSWORD`도 바꿔야 함)
   - 지금 Wi-Fi로 연결돼 있다면 Wi-Fi 정보, 유선이면 비워 둠
   - 시간대 `Asia/Seoul`
   - 서비스: **SSH 켜기, 비밀번호 인증 사용**
5. 쓰기 → 검증까지 끝나면 카드를 뺍니다.

### F. 지금 서버 기록 남기기 (옛 파이에서)

```sh
mkdir -p ~/migrate && cd /J-Framework/unlucky-strike/src
{
  echo "## os";       grep PRETTY_NAME /etc/os-release; uname -a; dpkg --print-architecture
  echo "## host";     hostname; ip -4 addr show | grep inet; ip route | head -3
  echo "## ssh";      sudo sshd -T | grep -E '^(port|passwordauthentication) '
  echo "## static ip (bullseye: dhcpcd)"; grep -vE '^\s*(#|$)' /etc/dhcpcd.conf 2>/dev/null | grep -A4 -i '^interface'
  echo "## crontab";  crontab -l 2>/dev/null; sudo crontab -l 2>/dev/null
  echo "## enabled services"; systemctl list-unit-files --type=service --state=enabled --no-legend | awk '{print $1}'
  echo "## fstab";    grep -vE '^\s*(#|$)' /etc/fstab
  echo "## docker";   docker version --format 'engine {{.Server.Version}} {{.Server.Arch}}'; docker ps -a --format '{{.Names}}\t{{.Image}}\t{{.Status}}'; docker volume ls
  echo "## media size"; docker run --rm -v src_media_volume:/v:ro postgres:19 du -sh /v
  echo "## git untracked/ignored"; git -C .. status --short --ignored
  echo "## power";    vcgencmd get_throttled
} > ~/migrate/inventory.txt 2>&1
cat ~/migrate/inventory.txt
```

확인할 것:

- `docker ps -a`에 이 compose(`src-...`) 밖의 컨테이너(예: grafana)가 있으면 따로 옮길지 정합니다.
- `crontab`에 줄이 있으면 새 파이에 다시 넣습니다.
- `ssh port`가 22가 아니면 6단계에서 같은 포트로 맞춥니다.
- `static ip`에 `static ip_address=`가 있으면 6단계에서 같은 IP로 맞춥니다. 없으면 공유기가 IP를 정해 주는 것이고,
  공유기의 고정 할당(DHCP 예약)은 파이의 MAC 주소 기준이라 카드를 바꿔도 같은 IP를 받습니다.

---

## 당일 순서

### 1. 쓰기 멈추고 마지막 DB 백업 (여기부터 사이트 중단)

옛 파이에서:

```sh
cd /J-Framework/unlucky-strike/src
docker compose stop web scheduler backup      # db는 켜 둠. 이후 DB에 쓰는 것이 없음
sh backup.sh                                  # backups/db-날짜.sql.gz
cp "$(ls -1t backups/db-*.sql.gz | head -1)" ~/migrate/db-final.sql.gz
ls -lh ~/migrate/db-final.sql.gz              # 0바이트가 아닌지
```

테이블별 행 수(복원 뒤 비교용):

```sh
docker compose exec -T db sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -At' > ~/migrate/counts-old.txt <<'SQL'
select table_name, (xpath('/row/c/text()', query_to_xml(format('select count(*) as c from public.%I', table_name), false, true, '')))[1]::text
from information_schema.tables where table_schema = 'public' and table_type = 'BASE TABLE' order by 1;
SQL
wc -l ~/migrate/counts-old.txt
```

### 2. 사진(미디어 볼륨), 저장소 폴더, ssh 키 묶기

```sh
docker compose stop nginx db                  # 파일이 바뀌지 않게
docker run --rm -v src_media_volume:/v:ro -v ~/migrate:/out postgres:19 tar cf /out/media.tar -C /v .
sudo tar czpf ~/migrate/repo.tgz -C ~/Desktop/deploy unlucky-strike    # 링크가 아닌 실제 폴더. .env*, 인증서, 백업, 바이너리 포함
tar czf ~/migrate/home-ssh.tgz -C ~ .ssh                                 # Mac 백업용 authorized_keys 등
sudo chown -R "$USER": ~/migrate
ls -lh ~/migrate
```

`repo.tgz`에 비밀 파일과 인증서 키가 들어 있습니다. 옮긴 뒤에는 Mac의 사본을 지우거나 안전한 곳에 둡니다.

### 3. Mac으로 복사

Mac 터미널에서:

```sh
mkdir -p ~/pi-migrate
scp -P <포트> -r johyukjun@<파이주소>:migrate/ ~/pi-migrate/
ls -lh ~/pi-migrate/migrate
```

### 4. 옛 파이 끄고 카드 바꾸기

```sh
sudo shutdown -h now
```

초록 LED가 꺼질 때까지 기다린 뒤 전원을 뽑고, 옛 카드를 빼서 **"OLD 32bit 보관"이라고 써 둡니다(포맷 금지)**.
새 카드(E단계)를 꽂고 전원을 켭니다. 첫 부팅은 파티션 확장 때문에 2~3분 걸립니다.

### 5. 새 OS 접속과 기본 설정

Mac에서 옛 호스트 키를 지우고 접속합니다(같은 주소라도 새 OS는 키가 다릅니다).

```sh
ssh-keygen -R <파이주소>; ssh-keygen -R "[<파이주소>]:<포트>"
ssh johyukjun@<파이주소>          # 아직은 22번 포트
```

파이에서:

```sh
sudo apt update && sudo apt full-upgrade -y
sudo apt install -y git
getconf LONG_BIT; dpkg --print-architecture    # 64, arm64
vcgencmd get_throttled                          # throttled=0x0
sudo reboot
```

### 6. ssh 포트와 고정 IP (F단계 기록이 22번/공유기 예약이면 건너뜀)

ssh 포트가 22가 아니었다면(지금은 바깥 10001번) 22번과 그 포트를 **둘 다** 엽니다.
공유기가 바깥 10001번을 파이의 22번으로 넘기는 경우도 있어서, 22번만 닫으면 바깥에서 접속이 끊깁니다.
`<포트>`는 숫자로 바꿔 넣습니다(그대로 넣으면 설정 오류로 ssh가 뜨지 않습니다).

```sh
printf 'Port 22\nPort <포트>\n' | sudo tee /etc/ssh/sshd_config.d/10-port.conf
sudo sshd -t && sudo systemctl restart ssh     # sshd -t가 아무것도 출력하지 않으면 정상
sudo ss -tlnp | grep sshd                       # :22, :<포트> 둘 다
systemctl is-active ssh.socket                  # active면: sudo systemctl daemon-reload && sudo systemctl restart ssh.socket
```

지금 연결을 끊기 전에 Mac의 새 터미널에서 바깥 주소와 내부 주소 둘 다 접속되는지 확인합니다
(이미 연결된 세션은 재시작해도 끊기지 않으니, 실패하면 그 창에서 고칩니다).
ssh가 아예 안 뜨면 모니터(마이크로 HDMI)와 키보드로 로그인해서 고칩니다.

새 OS의 OpenSSH 10은 `PerSourcePenalties`(로그인 없이 끊는 주소를 잠시 차단)가 기본으로 켜져 있어, GitHub Actions 배포 접속이
`ssh: handshake failed: connection reset by peer`로 끊긴 적이 있습니다(2026-12-10). 옛 OS처럼 끕니다.

```sh
echo 'PerSourcePenalties no' | sudo tee /etc/ssh/sshd_config.d/20-penalties.conf
sudo sshd -t && sudo systemctl restart ssh
```

파이에 고정 IP를 직접 넣었었다면(trixie는 dhcpcd 대신 NetworkManager):

```sh
nmcli -t -f NAME,DEVICE con show                # eth0 연결 이름 확인(예: netplan-eth0)
sudo nmcli con mod "<연결이름>" ipv4.method manual \
  ipv4.addresses <기존IP>/24 ipv4.gateway <공유기IP> ipv4.dns "<공유기IP> 1.1.1.1"
sudo nmcli con up "<연결이름>"                  # 접속이 끊기면 새 IP로 다시 접속
```

공유기의 포트 포워딩(80, 443, ssh)은 IP가 같으면 그대로입니다.

### 7. Docker 설치 (공식 Debian 저장소, arm64)

```sh
sudo apt install -y ca-certificates curl
sudo install -m 0755 -d /etc/apt/keyrings
sudo curl -fsSL https://download.docker.com/linux/debian/gpg -o /etc/apt/keyrings/docker.asc
sudo chmod a+r /etc/apt/keyrings/docker.asc
sudo tee /etc/apt/sources.list.d/docker.sources <<EOF
Types: deb
URIs: https://download.docker.com/linux/debian
Suites: $(. /etc/os-release && echo "$VERSION_CODENAME")
Components: stable
Architectures: $(dpkg --print-architecture)
Signed-By: /etc/apt/keyrings/docker.asc
EOF
sudo apt update
sudo apt install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
sudo usermod -aG docker "$USER"
exit                                            # 다시 로그인해야 docker 그룹이 적용됨
```

다시 접속해서:

```sh
docker version --format 'engine {{.Server.Version}} {{.Server.Arch}}'   # 29.x 이상, arm64
docker compose version
```

### 8. 파일 되살리기와 스택 올리기

Mac에서 파이로 복사:

```sh
scp -P <포트> -r ~/pi-migrate/migrate johyukjun@<파이주소>:
```

파이에서 저장소 폴더를 `/J-Framework` 아래에, ssh 키를 홈에 풀고 최신으로 맞춥니다.

```sh
sudo mkdir -p /J-Framework
sudo chown "$USER": /J-Framework
sudo tar xzpf ~/migrate/repo.tgz -C /J-Framework                  # → /J-Framework/unlucky-strike
tar xzf ~/migrate/home-ssh.tgz -C ~ && chmod 700 ~/.ssh
cd /J-Framework/unlucky-strike && git pull
cd src
ls unluckystrike/.env.prod unluckystrike/.env.prod.db unluckystrike/.env.route53   # 있는지만 확인(내용 출력 금지)
sudo ls data/certbot/conf/live/unluckystrike.com/                                  # fullchain.pem, privkey.pem
```

64비트 바이너리가 있으면 그것을 씁니다(D단계 PR 머지 뒤 배포가 한 번 돌았으면 있음).
없으면 옛 armv7 바이너리를 그대로 써도 됩니다. 파이 4의 64비트 커널은 32비트 정적 바이너리를 실행하고, 다음 배포 때 aarch64로 바뀝니다.

```sh
[ -f server/bin/unluckystrike-aarch64 ] && cp server/bin/unluckystrike-aarch64 server/bin/unluckystrike
chmod +x server/bin/unluckystrike
```

이미지 만들고, DB만 켜서 복원합니다.

```sh
docker compose build web nginx certbot          # certbot은 새 OS에 맞는 arm64 이미지로 다시 빌드
docker compose create                           # 컨테이너, 네트워크, 빈 볼륨 생성(아직 실행 안 함)
docker compose start db
until docker compose exec db pg_isready -q; do sleep 2; done
gunzip -c ~/migrate/db-final.sql.gz \
  | docker compose exec -T db sh -c 'psql -q -U "$POSTGRES_USER" -d "$POSTGRES_DB"' 2>&1 \
  | tee ~/migrate/restore.log | grep -i error   # 아무것도 안 나오면 정상
```

행 수 비교(1단계와 같은 쿼리):

```sh
docker compose exec -T db sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -At' > ~/migrate/counts-new.txt <<'SQL'
select table_name, (xpath('/row/c/text()', query_to_xml(format('select count(*) as c from public.%I', table_name), false, true, '')))[1]::text
from information_schema.tables where table_schema = 'public' and table_type = 'BASE TABLE' order by 1;
SQL
diff ~/migrate/counts-old.txt ~/migrate/counts-new.txt && echo "행 수 같음"
```

사진 되살리기:

```sh
docker run --rm -v src_media_volume:/v -v ~/migrate:/in postgres:19 tar xf /in/media.tar -C /v
docker run --rm -v src_media_volume:/v:ro postgres:19 du -sh /v   # F단계 크기와 비슷한지
```

나머지를 올립니다.

```sh
docker compose run --rm --no-deps web migrate   # 새 마이그레이션이 없으면 아무것도 안 함
docker compose up -d                            # --remove-orphans 쓰지 않기
docker compose ps                               # 모두 running
docker compose logs --tail 50 web nginx scheduler
```

### 9. 확인 (여기서 사이트 복구)

- 휴대폰 LTE(집 밖 네트워크)로 https://unluckystrike.com 홈, 도구 페이지, 블로그 글, 갤러리 사진이 열리는지
- `/admin/` 로그인 → `/admin/system/`: 작업 상태, DB 백업 목록, 빌드 정보
- 인증서 갱신이 되는지(DNS 방식이라 사이트에 영향 없음):

```sh
docker compose run --rm --entrypoint "certbot renew --dry-run" certbot
docker compose exec certbot docker ps --format '{{.Names}}' | head -3   # certbot이 nginx에 HUP을 보낼 수 있는지
```

- 백업: `sh backup.sh`로 한 번 만들어 보고 `docker compose logs --tail 20 backup`
- F단계에서 crontab이나 compose 밖의 컨테이너가 있었다면 다시 설정

### 10. 바깥 연결 정리

- **GitHub Actions 배포**: 경로 Secret은 C단계에서 이미 바꿨고, 사용자, 비밀번호, 포트, 주소가 같으면 더 바꿀 것이 없습니다
  (배포는 호스트 키를 검사하지 않음).
  다음 PR 머지 때 배포 로그에 `Docker arm64: using unluckystrike-aarch64`가 나오면 64비트 바이너리로 바뀐 것입니다.
- **Mac 백업 받기**: 받는 경로는 C단계에서 `/J-Framework/...`로 바꿨고, 8단계에서 `~/.ssh/authorized_keys`를 옮겼으니 키 로그인이 됩니다. Mac에서
  `ssh -p <포트> johyukjun@<파이주소> true`로 새 호스트 키를 한 번 받아 두고(백업 스크립트가 쓰는 주소 그대로),
  `launchctl kickstart -k gui/$(id -u)/com.unluckystrike.pull-backups` 후 `tail ~/Library/Logs/unluckystrike-backup.log`.
- Mac의 `~/pi-migrate`(비밀 파일 포함)는 며칠 문제없으면 지웁니다.

---

## 되돌리기

- **새 카드에서 막혔을 때(9단계 전)**: `sudo shutdown -h now` → 옛 카드를 다시 꽂고 켭니다. 모든 서비스가 `restart: always`라
  교체 직전 상태로 돌아옵니다(1단계에서 멈춘 web, scheduler, backup, nginx는 `cd /J-Framework/unlucky-strike/src && docker compose up -d`).
- **새 카드로 며칠 운영한 뒤 되돌릴 때**: 새 카드에서 `sh backup.sh`로 덤프를 받아 두고 옛 카드로 바꾼 뒤,
  `docs/backup.md`의 "복구"대로 옛 DB를 비우고 그 덤프를 붓습니다(덤프는 32/64비트 상관없음).
- **배포**: 지금 배포는 aarch64만 빌드하고, 파이의 Docker가 `arm64`가 아니면 멈춥니다. 옛 카드로 되돌려 계속 운영하려면
  PR 233("Deploy only the arm64 binary")을 되돌리는(revert) PR을 머지해야 32/64비트 겸용 배포로 돌아갑니다.
  옛 카드에서 사이트가 도는 것 자체는 배포와 상관없습니다(옛 바이너리가 그대로 있음).
- GitHub Secret `UNLUCKYSTRIKE_PATH`는 `/J-Framework/unlucky-strike`이고, 옛 카드에는 C단계의 링크가 있어 그대로 동작합니다.
- 옛 카드는 최소 2주, 새 카드로 문제없이 돌 때까지 그대로 보관합니다.

## 참고

- **USB SSD 부팅**: 파이 4는 USB 부팅을 지원합니다(EEPROM 기본 부팅 순서가 SD → USB). Imager로 SSD에 같은 OS를 굽고
  SD 카드를 뺀 채 USB 3.0(파란) 포트에 꽂으면 됩니다. 순서는 이 문서와 같고, SD보다 훨씬 오래 가고 빠릅니다.
  SSD는 전력을 더 쓰므로 공식 어댑터가 먼저입니다.
- 파이에서 Docker는 이제 `apt upgrade`로 계속 최신을 받습니다. Raspberry Pi OS 64비트는 Docker 문서의 "Debian" 설치법을 따릅니다
  (32비트 전용 "Raspberry Pi OS (armhf)" 문서가 아님).
- `docker compose down -v`, `--remove-orphans`는 어떤 경우에도 쓰지 않습니다.
