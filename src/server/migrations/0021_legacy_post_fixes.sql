-- Corrections to old blog posts (content only, no schema change).
--
-- Every changed post first gets a version in its edit history, so any of
-- these can be undone at /admin/posts/<id>/history/. A rewrite only applies
-- while the stored body is the one that was reviewed (SHA-256, line endings
-- and outer white space aside), and
-- a small correction only where its old text is still there; a post edited
-- since then, or another database, is left alone.

CREATE FUNCTION pg_temp.keep_version(post bigint) RETURNS void LANGUAGE sql AS $fn$
    INSERT INTO blog_post_revision (post_id, version_at, title, slug, author_id, status, body, upload_file, categories)
    SELECT p.id, p.last_modified, p.title, p.slug, p.author_id, p.status, coalesce(p.body, ''), coalesce(p.upload_file, ''),
           ARRAY(SELECT category_id::int8 FROM blog_post_categories WHERE post_id = p.id ORDER BY 1)
    FROM blog_post p WHERE p.id = post;
$fn$;

-- {{IMAGE}} in the new text stands for the post's own first image and
-- {{BODY}} for the whole old body.
CREATE FUNCTION pg_temp.rewrite_post(post bigint, old_sha256 text, new_title text, new_body text) RETURNS void LANGUAGE plpgsql AS $fn$
DECLARE
    old_body text;
BEGIN
    SELECT body INTO old_body FROM blog_post
        WHERE id = post AND status <> 2 AND encode(sha256(convert_to(btrim(replace(body, E'\r', ''), E' \t\n'), 'UTF8')), 'hex') = old_sha256 FOR UPDATE;
    IF old_body IS NULL THEN
        RETURN;
    END IF;
    PERFORM pg_temp.keep_version(post);
    UPDATE blog_post
        SET title = coalesce(new_title, title),
            body = replace(replace(new_body, '{{IMAGE}}', coalesce(substring(old_body FROM '<img [^>]*>'), '')), '{{BODY}}', old_body),
            last_modified = now()
        WHERE id = post;
END
$fn$;

-- One wrong word in the title and/or the body.
CREATE FUNCTION pg_temp.correct_post(post bigint, old_text text, new_text text) RETURNS void LANGUAGE plpgsql AS $fn$
BEGIN
    PERFORM 1 FROM blog_post WHERE id = post AND status <> 2 AND (position(old_text IN title) > 0 OR position(old_text IN body) > 0) FOR UPDATE;
    IF NOT FOUND THEN
        RETURN;
    END IF;
    PERFORM pg_temp.keep_version(post);
    UPDATE blog_post SET title = replace(title, old_text, new_text), body = replace(body, old_text, new_text), last_modified = now()
        WHERE id = post;
END
$fn$;

-- Wrong problem numbers and names, a wrong link, typing errors.
SELECT pg_temp.correct_post(3, '[백준 15469번] N과 M (1)', '[백준 15649번] N과 M (1)');
SELECT pg_temp.correct_post(52, '[백준 9905번] 1, 2, 3 더하기', '[백준 9095번] 1, 2, 3 더하기');
SELECT pg_temp.correct_post(80, '환상의 짝궁', '환상의 짝꿍');
SELECT pg_temp.correct_post(80, '알고리즘을 적용하요 구현하였다', '알고리즘을 적용하여 구현하였다');
SELECT pg_temp.correct_post(186, 'courses/30/lessons/120882', 'courses/30/lessons/120880');
SELECT pg_temp.correct_post(279, 'annoymous', 'anonymous');
SELECT pg_temp.correct_post(1, 'Least Common Multipe', 'Least Common Multiple');
SELECT pg_temp.correct_post(67, 'Enviroments', 'Environments');
SELECT pg_temp.correct_post(67, 'GUN/Linux', 'GNU/Linux');
SELECT pg_temp.correct_post(126, 'index.hmtl', 'index.html');
SELECT pg_temp.correct_post(155, 'pakage.json', 'package.json');
SELECT pg_temp.correct_post(156, '런타인 값', '런타임 값');
SELECT pg_temp.correct_post(256, '노란풍선', '노랑풍선');
SELECT pg_temp.correct_post(362, '금일록스(Goldilocks)', '골디락스(Goldilocks)');
SELECT pg_temp.correct_post(362, '다각적 분석이 필요합니다.</p>', '다각적 분석이 필요합니다.</p>

<p>최신 고용지표와 물가, 금리는 <a href="/projects/us-economy/">미국 경제지표</a> 페이지에서 확인할 수 있습니다.</p>');
SELECT pg_temp.correct_post(384, '**명명된 볼륨(named volume)**', '<strong>명명된 볼륨(named volume)</strong>');

-- 293: Markdown was pasted as plain text.
SELECT pg_temp.rewrite_post(293, 'f0c9b023791430e89508536d7a5614c789cd957cb78e5500bccd18ab78abb1fc', NULL, $body$<p>맥OS 사파리(Safari)에서 자주 쓰는 단축키를 용도별로 정리했습니다.</p>

<h2>기본 탐색</h2>
<div class="table-scroll"><table>
<thead><tr><th>동작</th><th>단축키</th></tr></thead>
<tbody>
<tr><td>새 탭 열기</td><td><code>Command + T</code></td></tr>
<tr><td>탭 닫기</td><td><code>Command + W</code></td></tr>
<tr><td>새 창 열기</td><td><code>Command + N</code></td></tr>
<tr><td>다음 탭</td><td><code>Control + Tab</code></td></tr>
<tr><td>이전 탭</td><td><code>Control + Shift + Tab</code></td></tr>
</tbody>
</table></div>

<h2>페이지 탐색</h2>
<div class="table-scroll"><table>
<thead><tr><th>동작</th><th>단축키</th></tr></thead>
<tbody>
<tr><td>페이지 새로고침</td><td><code>Command + R</code></td></tr>
<tr><td>뒤로 가기</td><td><code>Command + [</code></td></tr>
<tr><td>앞으로 가기</td><td><code>Command + ]</code></td></tr>
<tr><td>페이지 맨 위로</td><td><code>Command + ↑</code></td></tr>
<tr><td>페이지 맨 아래로</td><td><code>Command + ↓</code></td></tr>
</tbody>
</table></div>

<h2>검색과 북마크</h2>
<div class="table-scroll"><table>
<thead><tr><th>동작</th><th>단축키</th></tr></thead>
<tbody>
<tr><td>페이지 안에서 찾기</td><td><code>Command + F</code></td></tr>
<tr><td>주소·검색창으로 이동</td><td><code>Command + L</code></td></tr>
<tr><td>북마크 추가</td><td><code>Command + D</code></td></tr>
<tr><td>북마크 관리</td><td><code>Command + Option + B</code></td></tr>
<tr><td>읽기 목록에 추가</td><td><code>Shift + Command + D</code></td></tr>
</tbody>
</table></div>

<h2>개발자 도구</h2>
<div class="table-scroll"><table>
<thead><tr><th>동작</th><th>단축키</th></tr></thead>
<tbody>
<tr><td>웹 검사기 열기</td><td><code>Command + Option + I</code></td></tr>
<tr><td>JavaScript 콘솔 열기</td><td><code>Command + Option + C</code></td></tr>
</tbody>
</table></div>
<p>개발자 도구 단축키는 사파리 설정의 고급 탭에서 웹 개발자용 기능을 켠 뒤에 쓸 수 있습니다.</p>

<h2>기타</h2>
<div class="table-scroll"><table>
<thead><tr><th>동작</th><th>단축키</th></tr></thead>
<tbody>
<tr><td>전체 화면 전환</td><td><code>Control + Command + F</code></td></tr>
<tr><td>다운로드 목록 열기</td><td><code>Option + Command + L</code></td></tr>
</tbody>
</table></div>$body$);

-- 302: the chart had made-up figures (1,450 won in 2023; the real average was
-- 1,305.7). Replaced by a table of official figures.
SELECT pg_temp.rewrite_post(302, '5f9556e212e82c68ea34b3035e54fe78ef32e3831d6f054eeda53bc49515b29e', NULL, $body$<p>원/달러 환율은 여러 요인으로 움직이지만, 그중 한국과 미국의 <strong>금리 차이</strong>는 자금이 어느 통화로 향할지를 정하는 중요한 요인입니다. 금리 차이가 환율에 영향을 주는 경로와 2015년 이후 실제 수치를 함께 정리했습니다.</p>

<h2>1. 금리 차이와 자금 이동</h2>
<p>다른 조건이 같다면 투자 자금은 이자를 더 주는 통화로 움직입니다.</p>
<ul>
<li><strong>한국 금리가 더 높을 때:</strong> 원화 자산의 매력이 커져 원화 수요가 늘고, 원화 강세(원/달러 환율 하락) 요인이 됩니다.</li>
<li><strong>미국 금리가 더 높을 때:</strong> 달러 자산으로 자금이 이동해 달러 수요가 늘고, 원화 약세(원/달러 환율 상승) 요인이 됩니다.</li>
</ul>
<p>금리가 낮은 통화로 자금을 빌려 금리가 높은 통화에 투자하는 거래를 <strong>캐리 트레이드(Carry Trade)</strong>라고 합니다. 금리 차이가 벌어질수록 이런 거래의 유인이 커집니다.</p>

<h2>2. 2015년 이후 한미 금리와 환율</h2>
<div class="table-scroll"><table>
<thead><tr><th>연도</th><th>한국 기준금리(연말)</th><th>미국 기준금리 상단(연말)</th><th>금리 차(한국-미국)</th><th>원/달러 환율(연평균)</th></tr></thead>
<tbody>
<tr><td>2015</td><td>1.50%</td><td>0.50%</td><td>+1.00%p</td><td>1,131.0원</td></tr>
<tr><td>2016</td><td>1.25%</td><td>0.75%</td><td>+0.50%p</td><td>1,160.8원</td></tr>
<tr><td>2017</td><td>1.50%</td><td>1.50%</td><td>0.00%p</td><td>1,131.0원</td></tr>
<tr><td>2018</td><td>1.75%</td><td>2.50%</td><td>-0.75%p</td><td>1,100.2원</td></tr>
<tr><td>2019</td><td>1.25%</td><td>1.75%</td><td>-0.50%p</td><td>1,165.4원</td></tr>
<tr><td>2020</td><td>0.50%</td><td>0.25%</td><td>+0.25%p</td><td>1,180.3원</td></tr>
<tr><td>2021</td><td>1.00%</td><td>0.25%</td><td>+0.75%p</td><td>1,144.0원</td></tr>
<tr><td>2022</td><td>3.25%</td><td>4.50%</td><td>-1.25%p</td><td>1,291.4원</td></tr>
<tr><td>2023</td><td>3.50%</td><td>5.50%</td><td>-2.00%p</td><td>1,305.7원</td></tr>
<tr><td>2024</td><td>3.00%</td><td>4.50%</td><td>-1.50%p</td><td>1,363.4원</td></tr>
<tr><td>2025</td><td>2.50%</td><td>3.75%</td><td>-1.25%p</td><td>1,422.4원</td></tr>
</tbody>
</table></div>
<p>출처: 한국은행 경제통계시스템(ECOS), 미국 연방준비제도. 환율은 매매기준율의 연평균입니다.</p>

<h2>3. 표에서 볼 수 있는 것</h2>
<ul>
<li><strong>금리 차이가 환율과 함께 움직인 시기:</strong> 2022년 미국이 기준금리를 빠르게 올리면서 한미 금리가 역전됐고, 연평균 환율은 1,144원에서 1,291원으로 올랐습니다.</li>
<li><strong>금리 차이만으로 설명되지 않는 시기:</strong> 2018년에는 금리가 역전됐는데도 환율이 이 기간에서 가장 낮았습니다. 2024~2025년에는 금리 차이가 줄었지만 환율은 계속 올랐습니다.</li>
</ul>
<p>환율은 무역수지, 외국인 투자 자금, 달러의 전반적인 강세, 앞으로의 금리에 대한 시장의 기대에도 영향을 받습니다. 금리 차이는 방향을 가늠하는 요인 중 하나로 보는 편이 맞습니다.</p>

<h2>4. 환율 변화가 경제에 주는 영향</h2>
<ul>
<li><strong>수출입:</strong> 환율이 오르면(원화 약세) 수출품의 가격 경쟁력은 좋아지지만, 원유와 원자재 같은 수입품 가격이 올라 물가를 끌어올립니다.</li>
<li><strong>자본 유출입:</strong> 금리 차이가 크게 벌어지면 외국인 자금이 빠져나갈 수 있어, 한국은행이 기준금리를 정할 때 함께 고려합니다.</li>
</ul>

<h2>최신 수치 확인</h2>
<ul>
<li><a href="/projects/us-interest-rates/">미국 금리와 한미 금리 차</a></li>
<li><a href="/projects/exchange-rate/usd/">오늘 달러 환율과 1년 추이</a></li>
<li><a href="/projects/interest-rates/">한국 기준금리와 시장 금리</a></li>
</ul>
<p>이 글은 경제 개념을 설명하는 참고 자료이며 투자 권유가 아닙니다.</p>$body$);

-- 305: examples were squeezed into one line each and the message itself was
-- not explained. Messages checked on glibc 2.39.
SELECT pg_temp.rewrite_post(305, '4e16a649224160f0522419700f5c4d82ee559b2892132bf01d32145aa313d886', NULL, $body$<p><code>double free or corruption (out)</code>은 <code>free()</code>가 메모리를 돌려받는 순간 힙(heap)의 관리 정보가 깨진 것을 발견하고 프로그램을 중단시키면서 남기는 glibc 메시지입니다. 이름과 달리 같은 메모리를 두 번 해제했을 때보다 <strong>할당받은 크기를 넘겨서 쓴 경우</strong>에 더 자주 나옵니다.</p>

<h2>괄호 안의 (out)이 뜻하는 것</h2>
<p>glibc는 할당한 메모리 바로 앞에 크기 정보를 저장합니다. <code>free()</code>는 이 크기로 다음 메모리 블록의 위치를 계산하는데, 그 위치가 힙의 범위를 벗어나면 <code>(out)</code>을 출력합니다. 즉 <strong>크기 정보가 다른 값으로 덮어써졌다</strong>는 신호입니다.</p>
<div class="table-scroll"><table>
<thead><tr><th>메시지</th><th>주로 의심할 원인</th></tr></thead>
<tbody>
<tr><td><code>double free or corruption (out)</code></td><td>버퍼를 넘겨 써서 다음 블록의 크기 정보가 깨짐</td></tr>
<tr><td><code>double free or corruption (!prev)</code></td><td>큰 블록을 두 번 해제했거나 버퍼를 넘겨 씀</td></tr>
<tr><td><code>double free or corruption (top)</code></td><td>힙의 끝에 붙은 블록을 두 번 해제</td></tr>
<tr><td><code>double free or corruption (fasttop)</code></td><td>작은 블록을 연달아 두 번 해제</td></tr>
<tr><td><code>free(): double free detected in tcache 2</code></td><td>작은 블록을 두 번 해제(glibc 2.29 이후)</td></tr>
<tr><td><code>free(): invalid pointer</code></td><td><code>malloc()</code>이 돌려준 주소가 아닌 값을 해제</td></tr>
</tbody>
</table></div>

<h2>오류를 재현하는 예제</h2>
<p>24바이트를 할당받고 40바이트를 쓰면 바로 뒤에 있는 <code>data</code>의 크기 정보가 덮어써집니다.</p>
<pre><code class="language-c">#include &lt;stdio.h&gt;
#include &lt;stdlib.h&gt;
#include &lt;string.h&gt;

int main(void) {
    char *name = malloc(24);
    char *data = malloc(2000);

    memset(name, 'A', 40);   /* 24바이트를 받아 40바이트를 씀 */

    free(data);              /* 여기서 중단됨 */
    free(name);
    return 0;
}</code></pre>
<pre><code>$ gcc -g -o demo demo.c
$ ./demo
double free or corruption (out)
Aborted</code></pre>
<p>잘못된 코드는 <code>memset()</code> 줄이지만 프로그램은 <code>free(data)</code>에서 멈춥니다. 그래서 오류가 난 줄만 들여다보면 원인을 찾기 어렵습니다.</p>

<h2>자주 나오는 원인</h2>
<h3>1. 버퍼를 넘겨 쓰기 (Buffer Overflow)</h3>
<pre><code class="language-c">int *ptr = malloc(10 * sizeof(int));
ptr[10] = 1;                          /* 마지막 원소는 ptr[9] */

char *copy = malloc(strlen(src));     /* 끝의 '\0' 자리 1바이트가 빠짐 */
strcpy(copy, src);</code></pre>
<h3>2. 두 번 해제하기 (Double Free)</h3>
<pre><code class="language-c">char *ptr = malloc(100);
free(ptr);
free(ptr);</code></pre>
<h3>3. 해제한 메모리에 쓰기 (Use After Free)</h3>
<pre><code class="language-c">int *ptr = malloc(sizeof(int));
free(ptr);
*ptr = 10;</code></pre>
<h3>4. 할당받지 않은 주소 해제하기</h3>
<pre><code class="language-c">int *ptr;        /* 초기화하지 않은 포인터 */
free(ptr);</code></pre>

<h2>원인을 찾는 방법</h2>
<h3>AddressSanitizer</h3>
<p>컴파일 옵션만 추가하면 잘못 쓴 줄 번호를 바로 알려 줍니다. 가장 먼저 해 볼 방법입니다.</p>
<pre><code>$ gcc -g -fsanitize=address -o demo demo.c
$ ./demo
==ERROR: AddressSanitizer: heap-buffer-overflow
WRITE of size 40 ...
    #1 ... in main demo.c:9</code></pre>
<h3>Valgrind</h3>
<p>다시 컴파일하기 어려운 실행 파일에 씁니다. 실행 속도는 많이 느려집니다.</p>
<pre><code>$ valgrind ./demo
Invalid write of size 8
   ...
 Address ... is 0 bytes after a block of size 24 alloc'd</code></pre>

<h2>예방하는 습관</h2>
<ul>
<li>문자열을 복사할 메모리는 <code>strlen(src) + 1</code>로 할당합니다.</li>
<li>해제한 포인터에는 바로 <code>NULL</code>을 넣습니다. <code>free(NULL)</code>은 아무 일도 하지 않으므로 두 번 해제해도 안전합니다.</li>
<li>할당한 메모리를 어느 함수가 해제할지 한 곳으로 정해 둡니다.</li>
</ul>$body$);

-- 306: Markdown was pasted as plain text.
SELECT pg_temp.rewrite_post(306, 'c2292bfb22d796c01437c72df8a540db98c6b1cdadb5e55a8d78f07847c32ef9', NULL, $body$<p>유닉스와 리눅스에서 <code>pid</code>로 프로세스가 실행 중인지 확인하려면 <code>kill()</code> 시스템 호출에 신호 <code>0</code>을 보내면 됩니다. 신호 <code>0</code>은 실제로 전달되지 않고, 프로세스가 있는지와 신호를 보낼 권한이 있는지만 검사합니다.</p>

<h2>예제 코드</h2>
<pre><code class="language-c">#include &lt;errno.h&gt;
#include &lt;signal.h&gt;
#include &lt;stdio.h&gt;
#include &lt;stdlib.h&gt;
#include &lt;sys/types.h&gt;

int is_process_running(pid_t pid) {
    if (kill(pid, 0) == 0) {
        return 1;               /* 프로세스가 있음 */
    }
    return errno == EPERM;      /* 있지만 신호를 보낼 권한이 없음 */
}

int main(int argc, char *argv[]) {
    if (argc != 2) {
        fprintf(stderr, "Usage: %s &lt;pid&gt;\n", argv[0]);
        return EXIT_FAILURE;
    }

    pid_t pid = (pid_t)atoi(argv[1]);
    if (pid &lt;= 0) {
        fprintf(stderr, "pid must be a positive number\n");
        return EXIT_FAILURE;
    }

    printf("Process %d is %s.\n", (int)pid, is_process_running(pid) ? "running" : "not running");
    return 0;
}</code></pre>

<h2>반환값 읽는 법</h2>
<div class="table-scroll"><table>
<thead><tr><th>kill(pid, 0) 결과</th><th>뜻</th></tr></thead>
<tbody>
<tr><td><code>0</code></td><td>프로세스가 있고 신호를 보낼 수 있음</td></tr>
<tr><td><code>-1</code>, <code>errno == EPERM</code></td><td>프로세스는 있지만 다른 사용자의 것이라 권한이 없음</td></tr>
<tr><td><code>-1</code>, <code>errno == ESRCH</code></td><td>그 번호의 프로세스가 없음</td></tr>
</tbody>
</table></div>

<h2>주의할 점</h2>
<ul>
<li><code>pid</code>가 <code>0</code>이나 음수이면 프로세스 하나가 아니라 프로세스 그룹을 가리키므로 먼저 걸러야 합니다.</li>
<li>종료됐지만 부모가 <code>wait()</code>로 거두지 않은 좀비 프로세스도 있는 것으로 나옵니다.</li>
<li>프로세스가 끝난 뒤 같은 번호가 다른 프로세스에 다시 쓰일 수 있습니다. 오래 저장해 둔 <code>pid</code>라면 프로세스 이름이나 시작 시각도 함께 확인하는 편이 안전합니다.</li>
</ul>

<p>셸에서는 <code>kill -0 1234 &amp;&amp; echo running</code> 또는 <code>ps -p 1234</code>로 같은 확인을 할 수 있습니다.</p>$body$);

-- 349: Markdown (tables, code) was pasted as plain text.
SELECT pg_temp.rewrite_post(349, 'a6692eedda5862d86082e0892c52b514f58db1dbef69b811dd2411fd75d01a47', NULL, $body$<p>{{IMAGE}}</p>

<p><code>ROW_NUMBER()</code>, <code>RANK()</code>, <code>DENSE_RANK()</code>는 모두 행에 순위를 매기는 SQL 윈도우 함수입니다. 차이는 <strong>값이 같은 행(동점)을 처리하는 방식</strong>에 있습니다.</p>

<h2>한눈에 비교</h2>
<div class="table-scroll"><table>
<thead><tr><th>함수</th><th>동점 처리</th><th>다음 순위</th><th>2등이 두 명일 때</th><th>어울리는 용도</th></tr></thead>
<tbody>
<tr><td><code>ROW_NUMBER()</code></td><td>서로 다른 번호</td><td>이어서</td><td>1, 2, 3, 4</td><td>페이지 나누기, 그룹별 한 행만 고르기</td></tr>
<tr><td><code>RANK()</code></td><td>같은 순위</td><td>동점 수만큼 건너뜀</td><td>1, 2, 2, 4</td><td>대회 순위</td></tr>
<tr><td><code>DENSE_RANK()</code></td><td>같은 순위</td><td>건너뛰지 않음</td><td>1, 2, 2, 3</td><td>등급, 상위 N번째 값</td></tr>
</tbody>
</table></div>

<h2>기본 문법</h2>
<pre><code class="language-sql">함수() OVER (PARTITION BY 그룹컬럼 ORDER BY 정렬컬럼 DESC)</code></pre>
<p><code>PARTITION BY</code>는 순위를 새로 시작할 그룹을 나누고(생략하면 전체가 한 그룹), <code>ORDER BY</code>는 순위의 기준을 정합니다.</p>

<h2>예제: 부서별 급여 순위</h2>
<div class="table-scroll"><table>
<thead><tr><th>ID</th><th>Department</th><th>EmployeeName</th><th>Salary</th></tr></thead>
<tbody>
<tr><td>1</td><td>HR</td><td>Alice</td><td>9000</td></tr>
<tr><td>2</td><td>HR</td><td>Bob</td><td>8500</td></tr>
<tr><td>3</td><td>HR</td><td>Eve</td><td>8500</td></tr>
<tr><td>4</td><td>HR</td><td>Tom</td><td>8000</td></tr>
<tr><td>5</td><td>IT</td><td>Charlie</td><td>9500</td></tr>
<tr><td>6</td><td>IT</td><td>David</td><td>8900</td></tr>
<tr><td>7</td><td>IT</td><td>Emma</td><td>8900</td></tr>
<tr><td>8</td><td>IT</td><td>Frank</td><td>8700</td></tr>
</tbody>
</table></div>
<pre><code class="language-sql">SELECT Department,
       EmployeeName,
       Salary,
       ROW_NUMBER() OVER (PARTITION BY Department ORDER BY Salary DESC) AS row_num,
       RANK()       OVER (PARTITION BY Department ORDER BY Salary DESC) AS rank_num,
       DENSE_RANK() OVER (PARTITION BY Department ORDER BY Salary DESC) AS dense_num
FROM Employees
ORDER BY Department, row_num;</code></pre>
<div class="table-scroll"><table>
<thead><tr><th>Department</th><th>EmployeeName</th><th>Salary</th><th>row_num</th><th>rank_num</th><th>dense_num</th></tr></thead>
<tbody>
<tr><td>HR</td><td>Alice</td><td>9000</td><td>1</td><td>1</td><td>1</td></tr>
<tr><td>HR</td><td>Bob</td><td>8500</td><td>2</td><td>2</td><td>2</td></tr>
<tr><td>HR</td><td>Eve</td><td>8500</td><td>3</td><td>2</td><td>2</td></tr>
<tr><td>HR</td><td>Tom</td><td>8000</td><td>4</td><td>4</td><td>3</td></tr>
<tr><td>IT</td><td>Charlie</td><td>9500</td><td>1</td><td>1</td><td>1</td></tr>
<tr><td>IT</td><td>David</td><td>8900</td><td>2</td><td>2</td><td>2</td></tr>
<tr><td>IT</td><td>Emma</td><td>8900</td><td>3</td><td>2</td><td>2</td></tr>
<tr><td>IT</td><td>Frank</td><td>8700</td><td>4</td><td>4</td><td>3</td></tr>
</tbody>
</table></div>
<p>Bob과 Eve는 급여가 같습니다. <code>ROW_NUMBER()</code>는 2와 3으로 나누고, <code>RANK()</code>와 <code>DENSE_RANK()</code>는 둘 다 2로 매깁니다. 그다음 Tom은 <code>RANK()</code>에서 4, <code>DENSE_RANK()</code>에서 3이 됩니다.</p>

<h2>실제로 쓰는 예</h2>
<h3>부서별로 급여가 가장 높은 한 명</h3>
<p>윈도우 함수는 <code>WHERE</code>에 바로 쓸 수 없으므로 서브쿼리로 감쌉니다.</p>
<pre><code class="language-sql">SELECT Department, EmployeeName, Salary
FROM (
    SELECT e.*,
           ROW_NUMBER() OVER (PARTITION BY Department ORDER BY Salary DESC, ID) AS rn
    FROM Employees e
) t
WHERE rn = 1;</code></pre>
<h3>전체에서 두 번째로 높은 급여</h3>
<pre><code class="language-sql">SELECT DISTINCT Salary
FROM (
    SELECT Salary, DENSE_RANK() OVER (ORDER BY Salary DESC) AS dr
    FROM Employees
) t
WHERE dr = 2;</code></pre>

<h2>주의할 점</h2>
<ul>
<li><code>ROW_NUMBER()</code>는 동점 행의 순서를 보장하지 않습니다. 실행할 때마다 같은 결과가 필요하면 <code>ORDER BY Salary DESC, ID</code>처럼 겹치지 않는 컬럼을 덧붙입니다.</li>
<li>세 함수는 Oracle, SQL Server, PostgreSQL에서 쓸 수 있고 MySQL은 8.0, MariaDB는 10.2부터 지원합니다.</li>
</ul>$body$);

-- 350: Oracle now has an ARM build (Oracle Database Free 23.5+), so Apple
-- Silicon no longer needs x86 emulation; the HR account does not exist in
-- the images; commands are now copyable blocks.
SELECT pg_temp.rewrite_post(350, '2c6ed339a5f93a13d06a4d5e5180dbc376e33c5612e4756f0f15f162091531e2', NULL, $body$<p>{{IMAGE}}</p>

<p>Oracle Database는 macOS용 설치 파일이 없어 컨테이너로 실행합니다. Docker Desktop 없이 Homebrew, Colima, Docker CLI만으로 설치하고 접속하는 순서를 정리했습니다.</p>
<p><strong>Apple Silicon(M1 이후) 맥이라면</strong> Oracle Database Free를 쓰는 편이 좋습니다. 23.5 버전부터 ARM용 이미지가 나와 x86 에뮬레이션 없이 바로 실행됩니다. 예전 버전인 Oracle XE 21c가 꼭 필요할 때만 아래 <a href="#oracle-xe">Oracle XE 방법</a>을 사용하세요.</p>

<h2>1. Homebrew, Colima, Docker CLI 설치</h2>
<p>Homebrew가 없다면 먼저 설치합니다.</p>
<pre><code class="language-bash">/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"</code></pre>
<p>Colima는 맥에서 컨테이너를 실행해 주는 가벼운 오픈소스 도구이고, <code>docker</code>는 명령줄 클라이언트입니다.</p>
<pre><code class="language-bash">brew install colima docker
colima version
docker --version</code></pre>

<h2>2. Colima 시작</h2>
<pre><code class="language-bash">colima start --memory 4
docker ps</code></pre>
<p><code>--memory 4</code>는 가상 머신에 메모리 4GB를 준다는 뜻입니다. <code>docker ps</code>가 빈 목록을 보여 주면 준비가 끝난 것입니다.</p>

<h2>3. Oracle Database Free 실행</h2>
<pre><code class="language-bash">docker run -d --name oracle \
  -p 1521:1521 \
  -e ORACLE_PASSWORD=your_password \
  -e APP_USER=myuser \
  -e APP_USER_PASSWORD=my_password \
  -v oracle-volume:/opt/oracle/oradata \
  gvenzl/oracle-free</code></pre>
<div class="table-scroll"><table>
<thead><tr><th>옵션</th><th>뜻</th></tr></thead>
<tbody>
<tr><td><code>-p 1521:1521</code></td><td>Oracle 기본 포트를 맥에 연결</td></tr>
<tr><td><code>ORACLE_PASSWORD</code></td><td>관리자(SYS, SYSTEM) 비밀번호</td></tr>
<tr><td><code>APP_USER</code>, <code>APP_USER_PASSWORD</code></td><td>실습용 일반 계정을 함께 만듦</td></tr>
<tr><td><code>-v oracle-volume:...</code></td><td>컨테이너를 지워도 데이터가 남도록 볼륨에 저장</td></tr>
</tbody>
</table></div>
<p>처음 실행할 때는 데이터베이스를 준비하느라 시간이 걸립니다. 로그에 <code>DATABASE IS READY TO USE!</code>가 나오면 접속할 수 있습니다. 로그 화면은 Ctrl + C로 빠져나옵니다.</p>
<pre><code class="language-bash">docker logs -f oracle</code></pre>

<h2>4. SQL*Plus로 접속</h2>
<pre><code class="language-bash"># 관리자
docker exec -it oracle sqlplus system/your_password@//localhost/FREEPDB1

# 위에서 만든 일반 계정
docker exec -it oracle sqlplus myuser/my_password@//localhost/FREEPDB1</code></pre>
<p><code>SQL&gt;</code> 프롬프트가 나오면 접속된 것입니다. <code>exit</code>로 나갑니다. 테이블은 <code>SYSTEM</code> 대신 일반 계정에 만드는 것이 좋습니다.</p>

<h2>5. DBeaver로 접속</h2>
<p><a href="https://dbeaver.io/" rel="noopener noreferrer nofollow" target="_blank">DBeaver</a> 같은 GUI 도구에서는 다음 값을 넣습니다.</p>
<div class="table-scroll"><table>
<thead><tr><th>항목</th><th>Oracle Free</th><th>Oracle XE 21c</th></tr></thead>
<tbody>
<tr><td>Host</td><td>localhost</td><td>localhost</td></tr>
<tr><td>Port</td><td>1521</td><td>1521</td></tr>
<tr><td>Database(Service name)</td><td>FREEPDB1</td><td>XEPDB1</td></tr>
<tr><td>Username</td><td>myuser</td><td>myuser</td></tr>
</tbody>
</table></div>
<p>접속 방식은 SID가 아니라 <strong>Service name</strong>을 고릅니다.</p>

<h2 id="oracle-xe">6. Oracle XE 21c가 필요할 때</h2>
<p>Oracle XE는 ARM용이 없어 Apple Silicon에서는 Colima를 x86_64로 실행해야 합니다. 에뮬레이션이라 Free보다 느립니다. 이미 Colima를 쓰고 있다면 아래처럼 프로필을 따로 만들어 실행합니다.</p>
<pre><code class="language-bash">colima start x86 --arch x86_64 --memory 4
docker context use colima-x86

docker run -d --name oracle-xe \
  -p 1521:1521 \
  -e ORACLE_PASSWORD=your_password \
  -e APP_USER=myuser \
  -e APP_USER_PASSWORD=my_password \
  gvenzl/oracle-xe</code></pre>
<p>1521 포트를 함께 쓸 수 없으므로 앞에서 만든 <code>oracle</code> 컨테이너는 먼저 중지하세요.</p>

<h2>7. 중지와 다시 시작</h2>
<pre><code class="language-bash">docker stop oracle     # 데이터베이스 중지
docker start oracle    # 다시 시작
colima stop            # 가상 머신까지 종료해 메모리 반환</code></pre>

<h2>자주 묻는 문제</h2>
<ul>
<li><strong>HR 계정이 없습니다.</strong> 이 이미지에는 HR 샘플 스키마가 들어 있지 않습니다. 필요하면 Oracle이 공개한 <a href="https://github.com/oracle-samples/db-sample-schemas" rel="noopener noreferrer nofollow" target="_blank">db-sample-schemas</a> 저장소의 스크립트로 설치합니다.</li>
<li><strong>컨테이너가 바로 종료됩니다.</strong> <code>docker logs oracle</code>로 이유를 확인합니다. 메모리가 부족하면 <code>colima stop</code> 후 <code>--memory</code> 값을 늘려 다시 시작합니다.</li>
<li><strong>비밀번호를 잊었습니다.</strong> <code>docker exec oracle resetPassword 새비밀번호</code>로 관리자 비밀번호를 바꿉니다.</li>
</ul>$body$);

-- 372: "-cpde" is not a Pro*C option and CODE only changes the generated
-- prototypes; the option that decides whether headers are parsed is PARSE
-- (Pro*C/C++ Programmer's Guide, chapter 10).
SELECT pg_temp.rewrite_post(372, '9c4719c7cfab345091c32aeaaeabb95a0a2d649909d39d9c4f3de815f491f3cb', NULL, $body$<p>{{IMAGE}}</p>

<p><code>PCC-S-02014</code>는 Oracle Pro*C 프리컴파일러(<code>proc</code>)가 소스를 읽다가 <strong>이해하지 못하는 문법</strong>을 만났을 때 내는 오류입니다. 내가 쓴 코드가 아니라 <code>#include</code>로 따라 들어온 <strong>시스템 헤더 파일</strong>에서 나는 경우가 많습니다.</p>
<pre><code>Syntax error at line 000, column 00, file /usr/include/...:
PCC-S-02014, Encountered the symbol "..." when expecting one of the following: ...</code></pre>
<p>가장 먼저 볼 곳은 메시지의 <code>file</code> 부분입니다. 경로가 <code>/usr/include</code>로 시작하면 헤더 문제이고, 내 <code>.pc</code> 파일이면 그 줄의 코드를 고쳐야 합니다.</p>

<h2>왜 발생하나</h2>
<ul>
<li><strong>PARSE 옵션이 FULL일 때:</strong> <code>proc</code>는 내장된 C 파서로 소스와 헤더를 모두 해석합니다. 이 파서는 컴파일러보다 아는 문법이 적어서, 헤더에 새 C 문법이나 컴파일러 확장이 있으면 실패합니다. C++ 문법도 해석하지 못합니다.</li>
<li><strong>운영체제 업데이트로 헤더가 바뀌었을 때:</strong> RHEL 8.7과 Oracle Linux 8.7로 올린 뒤 이 오류가 난다는 사례가 Red Hat과 Oracle의 지원 문서에 올라와 있습니다. 소스를 고치지 않았는데 갑자기 실패했다면 최근 패키지 업데이트를 확인하세요.</li>
<li><strong>내 코드의 문법 오류:</strong> 세미콜론이나 괄호가 빠졌거나, <code>EXEC SQL</code> 문장을 잘못 쓴 경우입니다.</li>
</ul>

<h2>해결 방법 1: PARSE 옵션 바꾸기</h2>
<p>헤더를 해석하지 않게 하는 방법으로, 가장 먼저 시도할 만합니다.</p>
<pre><code>proc iname=sample.pc parse=none</code></pre>
<div class="table-scroll"><table>
<thead><tr><th>값</th><th>동작</th><th>호스트 변수 선언</th></tr></thead>
<tbody>
<tr><td><code>FULL</code>(기본값)</td><td>C 파서로 전체를 해석. C++ 문법은 해석하지 못함</td><td>아무 곳에나 가능</td></tr>
<tr><td><code>PARTIAL</code></td><td><code>#include</code>, <code>#ifdef</code> 같은 전처리 지시문은 처리</td><td>DECLARE SECTION 안에서만</td></tr>
<tr><td><code>NONE</code></td><td>전처리 지시문을 처리하지 않음. <code>SYS_INCLUDE</code> 값도 쓰이지 않음</td><td>DECLARE SECTION 안에서만</td></tr>
</tbody>
</table></div>
<p><code>PARTIAL</code>이나 <code>NONE</code>을 쓰면 SQL에서 사용하는 변수를 반드시 선언 구역 안에 두어야 합니다. 그렇지 않으면 이번에는 선언되지 않은 변수라는 오류가 납니다.</p>
<pre><code class="language-c">#include &lt;stdio.h&gt;
#include &lt;string.h&gt;

EXEC SQL INCLUDE SQLCA;

EXEC SQL BEGIN DECLARE SECTION;
    char username[31];
    int  emp_no;
EXEC SQL END DECLARE SECTION;</code></pre>
<p>Makefile을 쓴다면 <code>PROCFLAGS</code>처럼 <code>proc</code>에 넘기는 옵션에 추가하고, 서버 전체에 적용하려면 <code>$ORACLE_HOME/precomp/admin/pcscfg.cfg</code>에 <code>parse=none</code>을 한 줄 넣습니다. 이 파일은 다른 프로그램의 빌드에도 영향을 주므로 원본을 보관해 두세요.</p>

<h2>해결 방법 2: SYS_INCLUDE 경로 확인</h2>
<p><code>PARSE=FULL</code>을 유지해야 한다면 헤더 경로가 지금 서버의 컴파일러와 맞는지 확인합니다. <code>pcscfg.cfg</code>에 예전 gcc 버전의 경로가 남아 있는 경우가 흔합니다.</p>
<pre><code># 지금 gcc가 쓰는 헤더 경로
$ gcc -print-file-name=include

# 그 경로를 넣어서 실행
$ proc iname=sample.pc sys_include=\(/usr/include,/usr/lib/gcc/x86_64-redhat-linux/8/include\)</code></pre>

<h2>해결 방법 3: 문제가 되는 헤더만 건너뛰기</h2>
<p><code>proc</code>가 실행될 때만 정의되는 <code>ORA_PROC</code> 매크로를 이용하면, SQL과 관계없는 헤더를 프리컴파일 단계에서 제외할 수 있습니다. C 컴파일러는 이 헤더를 정상적으로 읽습니다. <code>#ifndef</code>를 처리하는 <code>PARSE=FULL</code>이나 <code>PARTIAL</code>에서 쓰는 방법입니다.</p>
<pre><code class="language-c">#ifndef ORA_PROC
#include &lt;sys/socket.h&gt;
#include "modern_library.h"
#endif</code></pre>

<h2>해결 방법 4: 패치와 패키지</h2>
<ul>
<li>Oracle 지원 계정이 있다면 My Oracle Support에서 <strong>Doc ID 2931232.1</strong>(OL 8.7 업그레이드 후 PCC-S-02014)과 사용 중인 버전의 Pro*C 패치를 확인합니다.</li>
<li>glibc 헤더 패키지를 이전 버전으로 내리는 방법은 보안 업데이트까지 되돌리게 됩니다. 운영 서버에서는 권하지 않으며, 원인을 확인하는 시험 환경에서만 사용하세요.</li>
</ul>

<h2>효과가 없는 방법</h2>
<p><code>code=ansi_c</code>는 이 오류의 해결책이 아닙니다. <code>CODE</code> 옵션은 <code>proc</code>가 <strong>만들어 내는</strong> C 코드의 함수 원형 형식(<code>ANSI_C</code>, <code>KR_C</code>, <code>CPP</code>)을 정할 뿐, 헤더를 해석하는 방식은 바꾸지 않습니다.</p>

<p>참고: <a href="https://docs.oracle.com/en/database/oracle/oracle-database/21/lnpcc/precompiler-options.html" rel="noopener noreferrer nofollow" target="_blank">Oracle Pro*C/C++ Programmer's Guide, Precompiler Options</a></p>$body$);

-- 363-369: seven slide decks without a word of text. The slides stay; each
-- gets a Korean title and a summary of what they say.
SELECT pg_temp.rewrite_post(363, 'c9c0b41a7af9437e9ae375e28fa1beda1fbe5fa1bd5e48bd0cfa173334abb015', '[인프라 구조] 집약형부터 재해 복구까지, 인프라 아키텍처 비교 (Infra Architecture)', $body$<p>서버를 어떻게 나누고 연결하는지에 따라 비용, 확장성, 장애 대응이 달라집니다. 슬라이드에서 다루는 여덟 가지 구조를 요약하고, 아래에 슬라이드 전체를 붙였습니다.</p>
<div class="table-scroll"><table>
<thead><tr><th>구조</th><th>장점</th><th>단점</th></tr></thead>
<tbody>
<tr><td>집약형(메인프레임)</td><td>한 대로 구성이 단순하고 안정적</td><td>도입·유지 비용이 크고 확장에 한계</td></tr>
<tr><td>분할형</td><td>저렴한 서버로 시작해 대수를 늘릴 수 있음</td><td>대수가 늘수록 관리가 복잡</td></tr>
<tr><td>클라이언트-서버</td><td>처리 일부를 클라이언트가 맡아 적은 서버로 많은 사용자 처리</td><td>클라이언트 소프트웨어를 계속 업데이트해야 함</td></tr>
<tr><td>3계층(3-tier)</td><td>프레젠테이션·애플리케이션·데이터로 나눠 부하 분산</td><td>구조가 더 복잡</td></tr>
<tr><td>단순 수평 분할(샤딩)</td><td>서버를 옆으로 늘려 확장, 서로 영향을 주지 않음</td><td>데이터를 한곳에서 보기 어렵고 모두 따로 업데이트해야 함</td></tr>
<tr><td>공유형</td><td>나뉜 시스템끼리 데이터를 참조</td><td>독립성과 데이터 계층의 확장성이 낮아짐</td></tr>
<tr><td>스탠바이형(HA)</td><td>장애가 나면 예비 서버로 전환</td><td>평소에는 예비 서버가 놀게 됨</td></tr>
<tr><td>재해 복구형(DR)</td><td>데이터센터 전체 장애 때 다른 지역에서 업무 재개</td><td>별도 장소에 같은 구성을 유지해야 함</td></tr>
</tbody>
</table></div>
<h2>슬라이드</h2>
{{BODY}}$body$);

SELECT pg_temp.rewrite_post(364, '508b77fdec662b5fa4dd4ee914e7395e6b8ee269ad4fce5c204ba5bb37f86058', '[인프라 구조] 서버 내부 구성과 3계층 시스템, 가상화 (Server)', $body$<p>랙에 꽂힌 서버 한 대의 안쪽부터 웹 요청이 처리되는 과정, 가상화 방식까지 정리한 슬라이드입니다.</p>
<ul>
<li><strong>랙:</strong> 폭 19인치이고 40~46칸으로 나뉩니다. 한 칸(약 4.5cm)을 1U라고 합니다.</li>
<li><strong>서버 내부:</strong> CPU, 메모리, PCI Express, 디스크가 버스로 연결되고, BMC가 서버의 하드웨어 상태를 따로 감시합니다.</li>
<li><strong>데이터가 지나는 길:</strong> CPU의 레지스터, L1·L2·L3 캐시, 메모리, HBA를 거쳐 스토리지까지 멀어질수록 느려집니다.</li>
<li><strong>프로세스와 메모리:</strong> Oracle DB는 모든 프로세스가 함께 쓰는 SGA와 프로세스마다 따로 쓰는 PGA로 메모리를 나눕니다.</li>
<li><strong>커널의 역할:</strong> 시스템 콜, 프로세스, 메모리, 네트워크, 파일 시스템, 드라이버를 관리합니다.</li>
<li><strong>웹 요청:</strong> 이름 해석, 웹 서버의 httpd 접수, 정적·동적 콘텐츠 구분 순서로 처리됩니다.</li>
<li><strong>가상화:</strong> 호스트 OS형, 하이퍼바이저형, 컨테이너형이 있습니다. 컨테이너는 호스트의 커널을 공유해 시작과 종료가 빠릅니다.</li>
</ul>
<h2>슬라이드</h2>
{{BODY}}$body$);

SELECT pg_temp.rewrite_post(365, '13883bd638bfa4dd0d8d4215475750d9f7a17aa555f819af8c311824f7aff898', '[인프라 구조] 기본 이론: 직렬·병렬, 동기·비동기, 큐, 배타 제어 (Infra Basic Theory)', $body$<p>인프라를 설계하고 성능 문제를 볼 때 반복해서 나오는 기본 개념을 짝지어 비교한 슬라이드입니다.</p>
<ul>
<li><strong>직렬과 병렬:</strong> 직렬은 단순하지만 자원을 여러 개 쓸 수 없습니다. 병렬은 처리량이 늘지만 작업을 나누고 합치는 비용과 배타 제어가 필요합니다.</li>
<li><strong>동기와 비동기:</strong> 동기는 끝났는지 확인하기 쉽지만 기다리는 시간을 활용하지 못합니다. 비동기는 그 시간에 다른 일을 할 수 있지만 구조가 복잡합니다.</li>
<li><strong>큐:</strong> CPU, 디스크, 네트워크 연결을 기다리는 줄입니다. 성능 문제가 생기면 큐의 길이부터 확인합니다.</li>
<li><strong>배타 제어:</strong> 공유 자원을 한 번에 하나만 쓰게 해 데이터가 어긋나는 것을 막습니다. 지나치면 병목이 됩니다.</li>
<li><strong>상태 유지와 무상태:</strong> 상태를 기억하면 세밀하게 제어할 수 있고, HTTP처럼 기억하지 않으면 단순하고 안정적입니다.</li>
<li><strong>고정 길이와 가변 길이:</strong> 가변 길이는 공간을 아끼는 대신 성능이 일정하지 않습니다.</li>
<li><strong>배열과 연결 리스트:</strong> 배열은 탐색이 빠르고, 연결 리스트는 추가와 삭제가 빠릅니다.</li>
<li><strong>해시와 트리:</strong> 해시는 같은 값을 찾는 검색에 강하고 범위 검색에 약합니다. 데이터베이스 인덱스는 주로 트리를 씁니다.</li>
</ul>
<h2>슬라이드</h2>
{{BODY}}$body$);

SELECT pg_temp.rewrite_post(366, '0332bb90b73195763e4f8e99d0e2811baa5b597bc60dd8df8eead19dda9b8889', '[인프라 구조] 응용 이론: 캐시, 폴링, 저널링, 복제 (Infra Applied Theory)', $body$<p>성능과 안정성을 높이기 위해 실제 시스템에서 쓰는 기법을 정리한 슬라이드입니다.</p>
<ul>
<li><strong>캐시:</strong> 자주 쓰는 데이터를 빨리 읽을 수 있는 곳에 둡니다. 참조가 많고 잃어도 되는 데이터에 어울리고, 갱신이 잦으면 효과가 작습니다. 시작 직후에는 캐시가 비어 있어 기대한 성능이 나오지 않을 수 있습니다.</li>
<li><strong>인터럽트와 폴링:</strong> 인터럽트는 일이 생기면 알려 주고, 폴링은 일정한 간격으로 상대에게 물어봅니다. 폴링 간격이 너무 짧으면 네트워크와 서버 부담이 커집니다.</li>
<li><strong>I/O 크기:</strong> 크게 잡으면 많은 양을 한 번에 옮겨 처리량이 좋고, 작게 잡으면 지연 시간이 짧습니다.</li>
<li><strong>저널링:</strong> 데이터 자체가 아니라 처리 내용(트랜잭션)을 기록해 두고, 장애가 나면 롤백과 롤포워드로 복구합니다. 트랜잭션은 짧게 설계하는 편이 좋습니다.</li>
<li><strong>복제:</strong> 데이터 손실을 막고 부하를 나눕니다. 갱신이 많은 시스템에서는 복제 비용이 커집니다.</li>
<li><strong>마스터-워커:</strong> 한쪽이 전체를 관리해 구현이 쉽지만, 마스터가 멈추면 관리할 수 없습니다.</li>
<li><strong>압축:</strong> 되풀이되는 패턴을 줄여 크기를 줄이는 대신 처리 시간이 늘어납니다. 원래대로 되돌릴 수 있는 방식과 없는 방식이 있습니다.</li>
<li><strong>오류 검출:</strong> 통신 중이나 메모리에서 데이터가 깨졌는지 확인하고 다시 처리합니다.</li>
</ul>
<h2>슬라이드</h2>
{{BODY}}$body$);

SELECT pg_temp.rewrite_post(367, 'b4a96ccffda5e1846f5059f5b66386356e805ef58875106390b9245bbe6e3e32', '[인프라 구조] 네트워크 구조: OSI 7계층과 TCP/IP 4계층 (Network Structure)', $body$<p>데이터가 애플리케이션에서 만들어져 상대 서버에 도착하기까지 계층별로 무슨 일이 일어나는지 정리한 슬라이드입니다.</p>
<div class="table-scroll"><table>
<thead><tr><th>TCP/IP 계층</th><th>하는 일</th><th>주소·단위</th></tr></thead>
<tbody>
<tr><td>애플리케이션</td><td>HTTP 같은 프로토콜. 통신 자체는 OS의 TCP/IP에 맡김</td><td>데이터</td></tr>
<tr><td>TCP</td><td>연결을 맺고(3-way handshake), 도착 확인(ACK)과 재전송, 흐름 제어</td><td>포트 번호(0~65535), 세그먼트</td></tr>
<tr><td>IP</td><td>최종 목적지까지 경로를 찾아 전달. TTL로 패킷이 끝없이 도는 것을 막음</td><td>IP 주소, 패킷</td></tr>
<tr><td>링크</td><td>같은 네트워크 안의 장비로 전달. 대표적으로 이더넷</td><td>MAC 주소, 프레임</td></tr>
</tbody>
</table></div>
<ul>
<li><strong>계층 구조의 장점:</strong> 각 계층은 자기 역할만 맡고 서로 정해진 방식으로만 주고받으므로, 한 계층을 바꿔도 다른 계층에 영향이 적습니다.</li>
<li><strong>MSS:</strong> 이더넷에서 한 세그먼트에 담을 수 있는 데이터는 보통 1460바이트입니다. 2000바이트를 보내면 1460바이트와 540바이트로 나뉩니다.</li>
<li><strong>윈도 크기:</strong> ACK를 기다리지 않고 보낼 수 있는 데이터의 양입니다. 하나씩 확인받으며 보내는 것보다 훨씬 빠릅니다.</li>
</ul>
<h2>슬라이드</h2>
{{BODY}}$body$);

SELECT pg_temp.rewrite_post(368, '0d5a1417fbc968db833d67a47e054deff7ee89aff1dbb2c448ab334f02d55c82', '[인프라 구조] 무정지 운영: 이중화, 모니터링, 백업 (Non-Stop Operation)', $body$<p>서비스가 멈추지 않게 하려면 구성 요소를 이중화하고, 장애를 감지하고, 데이터를 보호해야 합니다. 서버 안쪽부터 데이터센터까지 이중화하는 방법을 정리한 슬라이드입니다.</p>
<div class="table-scroll"><table>
<thead><tr><th>대상</th><th>이중화 방법</th></tr></thead>
<tbody>
<tr><td>서버 내부</td><td>전원과 팬을 여러 개 두고, 네트워크 카드는 보통 액티브-스탠바이로 구성</td></tr>
<tr><td>스토리지</td><td>RAID로 안정성과 성능을 높이고 용량을 확장</td></tr>
<tr><td>웹 서버</td><td>로드 밸런서가 상태를 확인하고 요청을 분배</td></tr>
<tr><td>DB 서버</td><td>액티브-스탠바이 클러스터, Shared Everything, Shared Nothing</td></tr>
<tr><td>네트워크 장비</td><td>L2 스위치 연결과 트렁크 포트, L3 스위치의 VRRP, STP로 경로 중복 관리</td></tr>
<tr><td>사이트</td><td>라우터부터 DB까지 같은 구성을 다른 장소에 준비</td></tr>
</tbody>
</table></div>
<ul>
<li><strong>로드 밸런서의 분배 방식:</strong> 차례로 나누는 라운드 로빈, 연결이 가장 적은 서버로 보내는 최소 연결, 응답 시간을 보는 방식이 있습니다. 정적 파일을 주는 웹 서버라면 단순한 방식으로 충분합니다.</li>
<li><strong>모니터링:</strong> 살아 있는지(ping, ps), 로그에 중요한 메시지가 있는지, CPU·메모리·디스크·네트워크 성능이 어떤지를 봅니다.</li>
<li><strong>백업:</strong> 얼마나 빨리 복구할지(RTO)와 어느 시점까지 되돌릴지(RPO)를 먼저 정합니다. 시스템 백업은 설치 직후와 큰 변경 때 서버를 멈춘 상태에서 받습니다.</li>
</ul>
<h2>슬라이드</h2>
{{BODY}}$body$);

SELECT pg_temp.rewrite_post(369, '10088181375a79da1ef914746e7eb34ce6acf4fafd21b2acf3359a9bcf5774a7', '[인프라 구조] 성능 개선: 응답 시간과 처리량 (Performance Improvement)', $body$<p>성능은 두 가지로 나눠 봅니다. <strong>응답 시간</strong>은 요청 하나를 처리하는 데 걸리는 시간이고, <strong>처리량</strong>은 일정한 시간 동안 처리한 양입니다.</p>
<ul>
<li><strong>응답 시간을 줄이는 방법:</strong> 더 빠른 장비로 바꾸기(스케일 업), 작업을 나눠 병렬로 처리하기, 여러 작업을 겹쳐 처리하기(다중화), I/O를 비동기로 바꾸기</li>
<li><strong>둘의 관계:</strong> 처리량이 한계에 가까워지면 기다리는 줄이 길어져 응답 시간도 나빠집니다. 어느 쪽이 문제인지 먼저 구분해야 맞는 대책을 고를 수 있습니다.</li>
</ul>
<h2>슬라이드</h2>
{{BODY}}$body$);
