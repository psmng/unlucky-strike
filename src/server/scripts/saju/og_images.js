// Regenerate the 사주 OG images (1200x630 PNG) from src/saju.rs.
// Run from src/server:  node scripts/saju/og_images.js src/saju.rs
// Needs Playwright with Chromium and a Korean font (Noto Sans KR or WenQuanYi Zen Hei).
const { chromium } = require('playwright');
const fs = require('fs');
const src = fs.readFileSync(process.argv[2], 'utf8');
const get = (re) => [...src.matchAll(re)].map(m => m[1]);
const slugs = get(/slug: "([a-z-]+)",\n        stem/g);
const stems = get(/stem: "(.)",/g), hanja = get(/hanja: "(.)",\n        element/g);
const els = get(/element: (\d),\n        yang/g).map(Number);
const natures = get(/nature: "([^"]+)"/g), titles = get(/title: "([^"]+)",\n        tagline/g);
const tags = get(/tags: \[("[^\]]+)\]/g).map(t => t.replace(/"/g, '').split(', '));
const C = [['#2e7d32','#eaf4ea','목','木'],['#c62828','#fbeaea','화','火'],['#a1791d','#f8f1de','토','土'],['#546e7a','#eef1f3','금','金'],['#1a3d7c','#e8edf6','수','水']];
const font = `"WenQuanYi Zen Hei", sans-serif`;
function page(body, bg, fg) {
  return `<html><body style="margin:0;width:1200px;height:630px;background:${bg};font-family:${font};color:#1d1d1d;overflow:hidden;position:relative">
  <div style="position:absolute;inset:0;border:14px solid ${fg};border-left-width:36px"></div>${body}
  <div style="position:absolute;left:80px;bottom:44px;font-size:28px;color:#555">unluckystrike.com · 사주 성격 테스트</div></body></html>`;
}
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1200, height: 630 } });
  for (let i = 0; i < 10; i++) {
    const [fg, bg, en, eh] = C[els[i]];
    const body = `<div style="position:absolute;right:60px;top:20px;font:700 400px/1 serif;color:${fg};opacity:.14">${hanja[i]}</div>
      <div style="position:absolute;left:80px;top:70px;font-size:36px;color:#555">사주 일간 성격 유형</div>
      <div style="position:absolute;left:80px;top:130px;font-size:60px;font-weight:700;color:${fg}">${stems[i]}${en}(${hanja[i]}${eh}) · ${natures[i]}</div>
      <div style="position:absolute;left:80px;top:230px;font-size:92px;font-weight:700">${titles[i]}</div>
      <div style="position:absolute;left:80px;top:380px;font-size:40px;color:${fg};font-weight:700">${tags[i].map(t => '#' + t).join('  ')}</div>
      <div style="position:absolute;right:70px;bottom:40px;font-size:30px;background:${fg};color:#fff;padding:12px 26px">나는 어떤 유형? →</div>`;
    await p.setContent(page(body, bg, fg));
    await p.screenshot({ path: `static/images/saju/${slugs[i]}.png` });
  }
  const chips = [0,1,2,3,4].map(e => `<span style="display:inline-block;width:150px;height:150px;margin-right:22px;background:${C[e][1]};border:4px solid ${C[e][0]};color:${C[e][0]};font:700 96px/150px serif;text-align:center">${C[e][3]}</span>`).join('');
  await p.setContent(page(`<div style="position:absolute;left:80px;top:60px;font-size:40px;color:#555">생년월일 + 10문항 · 무료</div>
    <div style="position:absolute;left:80px;top:120px;font-size:104px;font-weight:700;color:#a4161a">사주 성격 테스트</div>
    <div style="position:absolute;left:80px;top:265px;font-size:40px">타고난 나 × 지금의 나, 나는 어떤 유형일까?</div>
    <div style="position:absolute;left:80px;top:360px">${chips}</div>`, '#fff', '#a4161a'));
  await p.screenshot({ path: 'static/images/saju/og.png' });
  await b.close();
  console.log(slugs.length, stems.join(''), natures.join(','));
})();
