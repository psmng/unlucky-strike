# 방문 분석 대시보드 설정 (GA4 + Search Console)

관리자 페이지 `/admin/analytics/`는 스케줄러가 매일 03:00(KST)에 GA4와 Search Console에서 받아 DB에 쌓은 값을 보여 줍니다.
페이지는 DB만 읽고, Google API는 스케줄러(`sync_analytics`)만 부릅니다. 아래 설정은 한 번만 하면 됩니다(약 15분).

## 1. Google Cloud 프로젝트와 API

1. <https://console.cloud.google.com/> 에서 프로젝트를 하나 만듭니다(이름 예: `unluckystrike-analytics`). 결제 등록은 필요 없습니다.
2. **API 및 서비스 > 라이브러리**에서 아래 두 개를 찾아 **사용**을 누릅니다.
   - `Google Analytics Data API`
   - `Google Search Console API`

## 2. 서비스 계정과 JSON 키

1. **IAM 및 관리자 > 서비스 계정 > 서비스 계정 만들기**. 이름 예: `analytics-reader`. 역할(권한)은 주지 않고 **완료**.
2. 만든 계정을 눌러 **키 > 키 추가 > 새 키 만들기 > JSON**. `xxxx.json` 파일이 내려받아집니다.
   - 이 파일이 비밀번호입니다. 저장소에 올리거나 채팅에 붙여 넣지 마세요.
   - "키 생성이 정책으로 차단됨"이 나오면 조직 정책 `iam.disableServiceAccountKeyCreation` 때문입니다. 개인 Gmail 계정 프로젝트에서는 보통 나오지 않습니다.
3. 서비스 계정 이메일(`analytics-reader@<프로젝트>.iam.gserviceaccount.com`)을 복사해 둡니다.

## 3. GA4에 뷰어로 추가하고 속성 ID 확인

1. <https://analytics.google.com/> > **관리(톱니바퀴) > 속성 > 속성 액세스 관리 > + > 사용자 추가**.
2. 서비스 계정 이메일을 넣고, 역할 **뷰어**, "이메일로 새 사용자에게 알림" 체크 해제 > **추가**.
3. **관리 > 속성 > 속성 세부정보**에서 **속성 ID**(숫자 9~10자리)를 확인합니다.
   `G-Q1ZMP076V4`는 측정 ID라서 쓸 수 없습니다.

### (선택) 광고 수익을 보려면
**관리 > 제품 링크 > AdSense 링크**에서 AdSense 계정을 연결합니다. 연결한 날부터 GA4에 수익이 쌓이고(과거 소급 없음),
대시보드에 광고 수익·RPM·광고 노출 열이 생깁니다. 연결하지 않아도 나머지는 그대로 동작합니다.

## 4. Search Console에 사용자로 추가

1. <https://search.google.com/search-console> > 속성 `unluckystrike.com` 선택 > **설정 > 사용자 및 권한 > 사용자 추가**.
2. 서비스 계정 이메일, 권한 **제한됨**(읽기만 하면 충분) > **추가**.

도메인 속성(`sc-domain:unluckystrike.com`)과 URL 접두어 속성(`https://unluckystrike.com/`) 중 서비스 계정이 볼 수 있는 것을
자동으로 고릅니다. 둘 다 있으면 도메인 속성을 씁니다. 다른 속성을 쓰려면 `SEARCH_CONSOLE_SITE`로 지정합니다.

## 5. 라즈베리파이 `.env.prod`에 넣기

JSON 키 파일을 서버로 옮긴 뒤(예: `scp xxxx.json pi:~/`), 서버에서 저장소의 `src` 폴더로 가서 실행합니다.

```sh
cd <저장소>/src
echo "GA4_PROPERTY_ID=123456789" >> unluckystrike/.env.prod          # 3단계의 속성 ID
echo "GOOGLE_SERVICE_ACCOUNT_JSON=$(base64 -w0 ~/xxxx.json)" >> unluckystrike/.env.prod
shred -u ~/xxxx.json                                                 # 서버에 남은 키 파일 삭제
```

| 변수 | 필수 | 내용 |
|---|---|---|
| `GA4_PROPERTY_ID` | 예 | GA4 속성 ID(숫자) |
| `GOOGLE_SERVICE_ACCOUNT_JSON` | 예 | 서비스 계정 JSON 키를 base64로 한 줄로 만든 값(JSON 원문을 한 줄로 넣어도 됨) |
| `SEARCH_CONSOLE_SITE` | 아니오 | Search Console 속성을 직접 지정할 때만. 예: `sc-domain:unluckystrike.com` |

## 6. 적용과 과거 90일 채우기

이 기능이 들어간 PR이 배포된 뒤, 서버의 `src` 폴더에서:

```sh
docker compose up -d --force-recreate --no-deps scheduler          # 새 환경변수로 스케줄러 재시작
docker compose run --rm scheduler backfill-analytics 90            # 지난 90일 수집(최대 480일)
```

백필은 몇 분 걸릴 수 있습니다. 끝나면 `/admin/analytics/`에서 확인합니다. 이후로는 매일 03:00(KST)에 최근 5일을 다시 받아
갱신합니다(GA4는 하루, Search Console은 2~3일 늦게 확정되기 때문).

## 문제가 생기면

대시보드 위쪽 상태 줄에 원인이 나옵니다.

| 메시지 | 확인할 것 |
|---|---|
| `GOOGLE_SERVICE_ACCOUNT_JSON이 설정되지 않았습니다` | `.env.prod`에 넣은 뒤 스케줄러를 재시작했는지 |
| `Google 인증 실패(HTTP 400, invalid_grant)` | 키를 삭제했거나 서버 시계가 틀림 |
| `GA4 API 오류: HTTP 403 PERMISSION_DENIED` | GA4 속성 액세스에 서비스 계정을 추가했는지, 속성 ID가 맞는지, Analytics Data API를 켰는지 |
| `Search Console API 오류: HTTP 403` / `사용자로 추가되지 않았거나` | Search Console 사용자 추가, Search Console API 사용 설정 |
| `광고 지표를 받지 못했습니다` | AdSense 링크 상태(나머지 데이터는 정상 저장됨) |

수동 실행: `docker compose run --rm scheduler sync-analytics` (최근 5일).
