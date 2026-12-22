-- Two blog posts for the 연말정산 season, and links to them from two posts of
-- 2026-12-06 (content only, no schema change).
--
-- Applies only where post 391 (2027 payroll deductions) is published, so test
-- and development databases are left alone. The new posts take its author and
-- the Finance category; {{DOCUMENTS}} and {{DEPENDENTS}} become their numbers.
-- A post with the same title or slug is never overwritten. The changed posts
-- first get a version in their edit history (/admin/posts/<id>/history/); the
-- new ones can be unpublished or trashed in /admin/posts/.

DO $migration$
DECLARE
    author integer;
    category bigint;
    documents bigint;
    dependents bigint;
    addition record;
BEGIN
    SELECT author_id INTO author FROM blog_post WHERE id = 391 AND status = 1 AND title LIKE '2027년%';
    IF author IS NULL OR EXISTS (
        SELECT 1 FROM blog_post WHERE slug IN ('year-end-tax-simplified-service-documents', 'year-end-tax-dependent-deduction')
    ) THEN
        RETURN;
    END IF;
    SELECT id INTO category FROM blog_category WHERE lower(name) = 'finance' ORDER BY id LIMIT 1;

    INSERT INTO blog_post (title, slug, author_id, body, upload_file, created_on, last_modified, status)
    VALUES ('연말정산 간소화 서비스 1월 15일 개통: 조회 순서와 따로 챙길 서류', 'year-end-tax-simplified-service-documents', author, $body$<p>2026년 귀속 연말정산 간소화 서비스는 <strong>2027년 1월 15일(금)</strong>에 열릴 예정입니다. 카드 사용액, 보험료, 의료비처럼 여러 기관이 낸 자료를 홈택스에서 한 번에 받을 수 있지만, 월세처럼 아예 나오지 않는 항목도 있습니다. 1월에 할 일을 날짜순으로 정리하고, 직접 챙겨야 하는 서류를 표로 모았습니다.</p>

<h2>1월 일정</h2>
<div class="table-scroll"><table>
<thead><tr><th>날짜</th><th>할 일</th></tr></thead>
<tbody>
<tr><td>1월 14일(목)까지</td><td>일괄제공을 쓰는 회사가 근로자 명단을 홈택스에 등록</td></tr>
<tr><td>1월 15일(금)</td><td>간소화 서비스 개통. 공제 자료 조회 시작</td></tr>
<tr><td>1월 19일(화)까지</td><td>일괄제공을 쓰는 회사의 근로자가 자료 제공에 동의</td></tr>
<tr><td>1월 20일(수)</td><td>동의한 근로자의 자료를 국세청이 회사에 전달</td></tr>
<tr><td>1월 말 ~ 2월</td><td>회사가 정한 기한까지 공제신고서와 증빙 제출</td></tr>
</tbody>
</table></div>
<p>개통 첫날 자료는 바뀔 수 있습니다. 병원이나 학교가 뒤늦게 내거나 고친 자료가 있기 때문입니다. 2026년 1월에는 20일부터 확정 자료가 제공됐으니, 급하지 않다면 20일 이후에 내려받는 편이 안전합니다.</p>

<h2>조회 순서</h2>
<ol>
<li><strong>가족 자료 제공 동의를 먼저 받습니다.</strong> 성인 가족의 자료는 본인이 홈택스에서 동의해야 내 화면에 나옵니다. 미성년 자녀는 부모가 직접 조회를 신청하면 됩니다.</li>
<li><strong>근무한 달만 고릅니다.</strong> 카드 사용액, 의료비, 보험료, 교육비, 월세는 근로자로 일한 기간에 쓴 돈만 공제됩니다. 연도 중에 입사하거나 퇴사했다면 그 달만 선택하세요. 연금저축, IRP, 기부금, 국민연금 보험료는 근무 기간과 상관없이 1년 치가 대상입니다.</li>
<li><strong>항목별 금액을 확인합니다.</strong> 간소화 서비스는 기관이 낸 자료를 보여 줄 뿐, 공제 요건을 갖췄는지는 판단하지 않습니다.</li>
<li><strong>빠진 자료를 채워 회사에 냅니다.</strong> 회사가 일괄제공을 쓰면 동의만으로 간소화 자료가 전달되지만, 아래 표의 서류는 따로 내야 합니다.</li>
</ol>

<h2>간소화에 안 나오거나 빠지기 쉬운 서류</h2>
<div class="table-scroll"><table>
<thead><tr><th>항목</th><th>준비할 서류</th><th>받는 곳</th></tr></thead>
<tbody>
<tr><td>월세</td><td>주민등록표등본, 임대차계약서 사본, 계좌이체 확인서 등 월세를 낸 증빙</td><td>정부24, 은행</td></tr>
<tr><td>안경·콘택트렌즈</td><td>시력 교정용임을 확인할 수 있는 구입 영수증 (1명당 연 50만 원까지)</td><td>안경점</td></tr>
<tr><td>보청기·장애인 보장구</td><td>구입 또는 임차 영수증</td><td>판매처</td></tr>
<tr><td>중·고등학생 교복</td><td>구입 영수증 (1명당 연 50만 원까지)</td><td>교복 판매처</td></tr>
<tr><td>취학 전 자녀 학원비</td><td>교육비 납입증명서</td><td>학원, 체육시설</td></tr>
<tr><td>9세 미만·초등 2학년 이하 예체능 학원비</td><td>교육비 납입증명서 (2026년 귀속부터 새로 공제)</td><td>학원, 체육시설</td></tr>
<tr><td>일부 기부금</td><td>기부금영수증</td><td>종교단체, 기부 단체</td></tr>
<tr><td>빠진 의료비</td><td>진료비·약제비 영수증</td><td>병원, 약국</td></tr>
</tbody>
</table></div>
<p>이런 자료는 기관이 국세청에 낸 경우에만 화면에 보입니다. 먼저 조회해 보고, 없을 때만 직접 발급받으면 됩니다. 의료비가 빠졌다면 개통 직후 홈택스의 '조회되지 않는 의료비 신고센터'에 알릴 수도 있습니다. 2026년 1월에는 17일까지 받았고, 2027년 기한은 개통 때 공지를 확인하세요.</p>

<h2>화면에 보여도 공제받으면 안 되는 것</h2>
<ul>
<li><strong>소득 기준을 넘은 가족의 자료</strong>: 연 소득금액 100만 원(근로소득만 있으면 총급여 500만 원)을 넘은 가족은 기본공제 대상이 아닙니다. 국세청이 기준을 넘은 가족을 안내하지만 연말 소득까지 모두 반영하지는 못하므로 직접 확인해야 합니다. 자세한 기준은 <a href="/blog/{{DEPENDENTS}}">부양가족 공제 조건</a>에 정리했습니다.</li>
<li><strong>실손보험금을 받은 의료비</strong>: 보험금으로 돌려받은 금액은 의료비 공제에서 빼야 합니다.</li>
<li><strong>회사에서 비과세로 지원받은 학자금</strong>: 그만큼은 교육비 공제 대상이 아닙니다.</li>
</ul>

<h2>기한을 놓쳤다면</h2>
<p>회사에 서류를 못 냈더라도 공제가 사라지지는 않습니다. 5월 종합소득세 신고 기간에 직접 신고하거나, 신고 기한이 지난 뒤 5년 안에 경정청구를 하면 돌려받을 수 있습니다. 월세처럼 회사에 알리고 싶지 않은 항목을 이렇게 따로 신청하는 방법도 있습니다.</p>

<p>자료를 받기 전에 환급액을 미리 가늠하려면 <a href="/projects/year-end-tax-calculator/">연말정산 계산기</a>에 총급여와 카드 사용액, 월세를 넣어 보세요. 지난해 세법과 달라진 점, 2027년 소득부터 바뀌는 기준도 같은 페이지에 있습니다.</p>

<p><small>출처: <a href="https://www.nts.go.kr/nts/na/ntt/selectNttInfo.do?nttSn=1356780" target="_blank" rel="noopener noreferrer">국세청 보도자료(2026.12.16.)</a>, 2026년 1월 간소화 서비스 개통 보도(<a href="https://www.etoday.co.kr/news/view/2545344" target="_blank" rel="noopener noreferrer">이투데이</a>, <a href="https://view.asiae.co.kr/article/2026011410040665435" target="_blank" rel="noopener noreferrer">아시아경제</a>). 2026년 12월 22일 기준이며, 최종 기준은 국세청 안내를 따르세요.</small></p>$body$, '', now(), now(), 1)
    RETURNING id INTO documents;

    INSERT INTO blog_post (title, slug, author_id, body, upload_file, created_on, last_modified, status)
    VALUES ('연말정산 부양가족 공제 조건: 소득 100만 원, 나이, 부모님 국민연금 기준', 'year-end-tax-dependent-deduction', author, $body$<p>부양가족 1명을 올리면 소득에서 150만 원을 빼 줍니다. 세율 15% 구간이면 지방소득세까지 24만 7,500원, 24% 구간이면 39만 6,000원이 줄어듭니다. 대신 나이와 소득 조건을 잘못 보고 올리면 나중에 세금과 가산세를 함께 내야 합니다. 2027년 1~2월에 하는 2026년 귀속 연말정산 기준으로 조건을 정리했습니다.</p>

<h2>관계별 조건</h2>
<div class="table-scroll"><table>
<thead><tr><th>관계</th><th>나이 (2026년 귀속)</th><th>함께 살아야 하나</th></tr></thead>
<tbody>
<tr><td>배우자</td><td>제한 없음</td><td>아니요</td></tr>
<tr><td>부모·조부모 (배우자의 부모 포함)</td><td>60세 이상, 1966년 12월 31일 이전 출생</td><td>아니요, 실제로 부양하면 따로 살아도 됨</td></tr>
<tr><td>자녀·손자녀</td><td>20세 이하, 2006년 1월 1일 이후 출생</td><td>아니요</td></tr>
<tr><td>형제자매 (배우자의 형제자매 포함)</td><td>20세 이하 또는 60세 이상</td><td>예, 주민등록 주소가 같아야 함 (취학·요양 등 예외)</td></tr>
</tbody>
</table></div>
<p>장애인은 나이 조건을 보지 않습니다. 소득 조건은 배우자를 포함해 모든 가족에게 똑같이 적용됩니다.</p>

<h2>소득 100만 원은 수입이 아니라 소득금액</h2>
<p>기준은 1년 동안 번 돈 전체가 아니라, 비용이나 공제를 뺀 <strong>소득금액의 합계</strong>입니다. 그래서 소득 종류마다 실제로 벌 수 있는 금액이 다릅니다.</p>
<div class="table-scroll"><table>
<thead><tr><th>가족의 소득</th><th>공제받을 수 있는 기준</th></tr></thead>
<tbody>
<tr><td>근로소득만 있음</td><td>총급여 500만 원 이하</td></tr>
<tr><td>일용근로</td><td>금액과 상관없이 가능 (분리과세)</td></tr>
<tr><td>국민연금 등 공적연금만 있음</td><td>과세 대상 연금액 약 516만 원 이하</td></tr>
<tr><td>기초연금·유족연금·장애연금·실업급여</td><td>소득으로 세지 않음</td></tr>
<tr><td>사업·프리랜서</td><td>수입에서 필요경비를 뺀 금액이 100만 원 이하</td></tr>
<tr><td>이자·배당</td><td>원천징수된 금액이 연 2,000만 원 이하면 세지 않음</td></tr>
<tr><td>퇴직금</td><td>퇴직금이 100만 원을 넘으면 그해에는 불가</td></tr>
<tr><td>부동산·주식 양도</td><td>양도차익에서 기본공제 250만 원을 빼기 전 금액이 100만 원 이하</td></tr>
</tbody>
</table></div>

<h3>부모님이 국민연금을 받는다면</h3>
<p>국민연금은 2002년 이후에 낸 보험료로 받는 몫에만 세금이 붙습니다. 통장에 들어온 연금이 연 516만 원을 넘어도 과세 대상 금액은 그보다 적을 수 있습니다. 과세 대상 연금액이 516만 원이면 연금소득공제 약 416만 원을 빼고 소득금액이 100만 원 아래로 내려갑니다. 정확한 금액은 국민연금공단의 연금소득 원천징수영수증에서 확인할 수 있습니다.</p>

<h3>올해 집을 팔았거나 퇴직했다면</h3>
<p>평소 소득이 없는 부모님도 2026년에 집을 팔아 양도차익이 생겼거나 퇴직금을 받았다면 그해에는 기본공제를 받을 수 없는 경우가 많습니다. 실수가 가장 잦은 부분이니 연말정산 전에 꼭 물어보세요.</p>

<h2>2027년 소득부터 300만 원으로 완화</h2>
<p>2026년 12월 2일 국회를 통과한 소득세법 개정으로 소득금액 기준은 100만 원에서 <strong>300만 원</strong>으로, 근로소득만 있을 때의 총급여 기준은 500만 원에서 <strong>750만 원</strong>으로 올라갑니다. 다만 2027년에 번 소득부터라서 2028년 초 연말정산에 처음 쓰입니다. 이번 연말정산에 300만 원 기준으로 가족을 올리면 과다공제가 됩니다.</p>

<h2>기본공제가 안 돼도 남는 공제</h2>
<div class="table-scroll"><table>
<thead><tr><th>항목</th><th>나이 조건</th><th>소득 조건</th></tr></thead>
<tbody>
<tr><td>의료비</td><td>보지 않음</td><td>보지 않음</td></tr>
<tr><td>신용카드 등 사용액</td><td>보지 않음</td><td>필요 (형제자매 사용액은 제외)</td></tr>
<tr><td>대학생 자녀 등록금</td><td>보지 않음</td><td>2026년 귀속부터 보지 않음</td></tr>
<tr><td>보장성 보험료</td><td>필요</td><td>필요</td></tr>
</tbody>
</table></div>
<p>예를 들어 소득이 없는 23세 대학생 자녀는 기본공제 150만 원은 못 받지만, 자녀의 의료비와 등록금, 카드 사용액은 부모가 공제받을 수 있습니다. 다만 다른 가족이 이미 기본공제로 올린 사람의 의료비는 공제받을 수 없습니다.</p>

<h2>함께 확인할 추가 공제</h2>
<ul>
<li><strong>경로우대</strong>: 기본공제를 받는 가족이 70세 이상(1956년 12월 31일 이전 출생)이면 1명당 100만 원을 더 뺍니다.</li>
<li><strong>장애인</strong>: 1명당 200만 원을 더 뺍니다.</li>
<li><strong>한부모·부녀자</strong>: 조건에 맞으면 각각 100만 원, 50만 원입니다. 둘 다 해당하면 한부모 공제만 받습니다.</li>
<li><strong>자녀세액공제</strong>: 기본공제를 받는 자녀 중 9세 이상이 대상이고 2017년생은 빠집니다. 이번에는 2006~2016년생 자녀가 해당하며 1명 25만 원, 2명 55만 원입니다.</li>
</ul>

<h2>맞벌이는 한 사람만</h2>
<p>같은 가족을 부부나 형제가 나누어 올릴 수 없습니다. 자녀 1명은 부부 중 한 사람만, 부모님은 형제 중 한 사람만 공제받습니다. 보통은 세율이 높은 쪽이 올리는 편이 유리합니다. 다만 자녀 의료비는 자녀를 기본공제로 올린 사람만 공제받고 총급여의 3%를 넘은 금액부터 계산하므로, 의료비가 많은 해에는 총급여가 적은 쪽이 자녀를 올리는 편이 나을 수 있습니다. 배우자의 의료비는 실제로 낸 사람이 공제받습니다.</p>

<p><a href="/projects/year-end-tax-calculator/">연말정산 계산기</a>에서 기본공제 인원을 바꿔 가며 부부 각각의 결과를 비교해 보세요. 가족 나이가 헷갈리면 <a href="/projects/age-calculator/">만 나이 계산기</a>로 확인할 수 있습니다. 1월에 낼 서류와 일정은 <a href="/blog/{{DOCUMENTS}}">간소화 서비스 조회 순서와 따로 챙길 서류</a>에 정리했습니다.</p>

<p><small>출처: <a href="https://www.nts.go.kr/nts/na/ntt/selectNttInfo.do?nttSn=1356780" target="_blank" rel="noopener noreferrer">국세청 보도자료(2026.12.16.)</a>, <a href="https://www.npsonair.kr/advantages/detail.html?strIdx=2491" target="_blank" rel="noopener noreferrer">국민연금공단</a>, <a href="https://m.easylaw.go.kr/MOB/OnhunqnaInfoRetrieve.laf?onhunqnaAstSeq=89&amp;onhunqueSeq=4430" target="_blank" rel="noopener noreferrer">찾기쉬운 생활법령정보</a>, <a href="https://www.nts.go.kr/nts/na/ntt/selectNttInfo.do?nttSn=1347707&amp;mi=" target="_blank" rel="noopener noreferrer">국세청 맞벌이 부부 의료비 안내</a>, <a href="https://www.intn.co.kr/news/articleView.html?idxno=3000711" target="_blank" rel="noopener noreferrer">국세신문</a>. 2026년 12월 22일 기준이며, 개별 사례는 국세상담센터(126)에서 확인하세요.</small></p>$body$, '', now(), now(), 1)
    RETURNING id INTO dependents;

    UPDATE blog_post SET body = replace(replace(body, '{{DOCUMENTS}}', documents::text), '{{DEPENDENTS}}', dependents::text)
        WHERE id IN (documents, dependents);
    IF category IS NOT NULL THEN
        INSERT INTO blog_post_categories (post_id, category_id) VALUES (documents, category), (dependents, category);
    END IF;

    -- A closing section for two earlier posts, unless one already links there.
    FOR addition IN
        SELECT * FROM (VALUES
            (391::bigint, '2027년%', $body$
<h2>1~2월 연말정산은 2026년 기준</h2>
<p>위 요율은 2027년 1월 월급부터 적용됩니다. 2027년 1~2월에 하는 연말정산은 2026년에 받은 급여와 2026년에 낸 보험료로 계산하므로 이번 인상과는 관계가 없습니다. 환급액은 <a href="/projects/year-end-tax-calculator/">연말정산 계산기</a>로 미리 확인하고, 1월 15일에 열리는 <a href="/blog/{{DOCUMENTS}}">간소화 서비스의 조회 순서와 따로 챙길 서류</a>도 함께 보세요.</p>$body$),
            (390::bigint, '%연 나이%', $body$
<h2>연말정산은 태어난 해로 확인</h2>
<p>연말정산 부양가족 공제의 나이 조건은 그해에 해당 나이가 되는지로 봅니다. 2026년 귀속은 자녀가 2006년 1월 1일 이후 출생, 부모님이 1966년 12월 31일 이전 출생이면 생일과 상관없이 나이 조건을 채웁니다. 소득 조건까지 포함한 기준은 <a href="/blog/{{DEPENDENTS}}">연말정산 부양가족 공제 조건</a>에 정리했습니다.</p>$body$)
        ) AS a(post, title_like, html)
    LOOP
        CONTINUE WHEN NOT EXISTS (
            SELECT 1 FROM blog_post WHERE id = addition.post AND status = 1 AND title LIKE addition.title_like
                AND position('연말정산 계산기' IN coalesce(body, '')) = 0 AND position('부양가족 공제' IN coalesce(body, '')) = 0
        );
        INSERT INTO blog_post_revision (post_id, version_at, title, slug, author_id, status, body, upload_file, categories)
            SELECT p.id, p.last_modified, p.title, p.slug, p.author_id, p.status, coalesce(p.body, ''), coalesce(p.upload_file, ''),
                   ARRAY(SELECT category_id::int8 FROM blog_post_categories WHERE post_id = p.id ORDER BY 1)
            FROM blog_post p WHERE p.id = addition.post;
        UPDATE blog_post
            SET body = coalesce(body, '') || replace(replace(addition.html, '{{DOCUMENTS}}', documents::text), '{{DEPENDENTS}}', dependents::text),
                last_modified = now()
            WHERE id = addition.post;
    END LOOP;
END
$migration$;
