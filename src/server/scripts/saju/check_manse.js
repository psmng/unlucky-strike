// Check the 만세력 code in static/projects/js/saju-personality-test.js against
// reference charts (from lunar_python 1.4, with Seoul solar time = KST - 32 min).
// Run from src/server:  node scripts/saju/check_manse.js
const fs = require("fs");
const src = fs.readFileSync("static/projects/js/saju-personality-test.js", "utf8");
const calc = src.slice(src.indexOf("// ---- 만세력 계산"), src.indexOf("// ---- 성향 질문"));
const compute = new Function(calc + "; return compute;")();

const CASES = [
  [[1990, 5, 15, 10, 30], ["庚午", "辛巳", "庚辰", "辛巳"]],
  [[2024, 2, 4, 17, 26], ["癸卯", "乙丑", "戊戌", "庚申"]], // 입춘 17:27 직전
  [[2024, 2, 4, 17, 28], ["甲辰", "丙寅", "戊戌", "庚申"]], // 입춘 직후
  [[2000, 1, 1, 0, 10], ["己卯", "丙子", "戊午", "壬子"]],
  [[1985, 12, 31, 23, 45], ["乙丑", "戊子", "乙巳", "丙子"]], // 자시: 다음 날 일주
  [[1977, 7, 7, 7, 7], ["丁巳", "丙午", "乙丑", "己卯"]],
  [[2025, 1, 5, 11, 32], ["甲辰", "丙子", "甲戌", "庚午"]], // 소한 11:33 직전
  [[2025, 1, 5, 11, 34], ["甲辰", "丁丑", "甲戌", "庚午"]],
  [[2010, 10, 10, 23, 31], ["庚寅", "丙戌", "癸巳", "癸亥"]], // 자시 시작(23:32) 직전
  [[1999, 12, 31, 23, 59], ["己卯", "丙子", "戊午", "壬子"]],
];

let failed = 0;
for (const [[year, month, day, hour, minute], want] of CASES) {
  const r = compute({ year, month, day, hour, minute, longitude: 126.98 });
  const got = [r.year, r.month, r.day, r.hour].map((p) => p.hanja);
  const ok = got.join() === want.join();
  if (!ok) failed++;
  console.log(ok ? "ok  " : "FAIL", [year, month, day, hour, minute].join("-"), got.join(" "), ok ? "" : "want " + want.join(" "));
}
process.exit(failed ? 1 : 0);
