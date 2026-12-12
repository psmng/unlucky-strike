// Check static/js/korean-lunar.js against KASI dates (sampled from the
// korean-lunar-calendar package; scripts/lunar/check_table.py checks every day).
// Run from src/server:  node scripts/lunar/check_lunar.js
require("../../static/js/korean-lunar.js");
const L = globalThis.KoreanLunar;

// [양력], [음력 년, 월, 일, 윤달]
const CASES = [
  [[1900, 1, 31], [1900, 1, 1, false]],
  [[2050, 12, 31], [2050, 11, 18, false]],
  [[1912, 1, 1], [1911, 11, 13, false]],
  [[1954, 3, 21], [1954, 2, 17, false]],
  [[1961, 8, 10], [1961, 6, 29, false]],
  [[1903, 10, 20], [1903, 9, 1, false]],
  [[1911, 12, 20], [1911, 11, 1, false]],
  [[2023, 3, 22], [2023, 2, 1, true]],
  [[2020, 5, 23], [2020, 4, 1, true]],
  [[2025, 7, 25], [2025, 6, 1, true]],
  [[2028, 6, 23], [2028, 5, 1, true]],
  [[2027, 2, 7], [2027, 1, 1, false]],
  [[2027, 9, 15], [2027, 8, 15, false]],
  [[2026, 2, 17], [2026, 1, 1, false]],
  [[2026, 9, 25], [2026, 8, 15, false]],
  [[1958, 3, 10], [1958, 1, 20, false]],
  [[1927, 2, 25], [1927, 1, 24, false]],
  [[1970, 12, 5], [1970, 11, 7, false]],
  [[2016, 11, 17], [2016, 10, 18, false]],
  [[1908, 9, 30], [1908, 9, 6, false]],
  [[1913, 1, 30], [1912, 12, 24, false]],
  [[2047, 6, 12], [2047, 5, 19, false]],
  [[1996, 3, 27], [1996, 2, 9, false]],
  [[1916, 12, 21], [1916, 11, 27, false]],
  [[1965, 9, 12], [1965, 8, 17, false]],
  [[2004, 8, 26], [2004, 7, 11, false]],
  [[1910, 6, 29], [1910, 5, 23, false]],
  [[1991, 2, 18], [1991, 1, 4, false]],
  [[1938, 8, 10], [1938, 7, 15, false]],
  [[1906, 10, 24], [1906, 9, 7, false]],
  [[1915, 7, 4], [1915, 5, 22, false]],
  [[1977, 11, 22], [1977, 10, 12, false]],
  [[1975, 2, 12], [1975, 1, 2, false]],
  [[1912, 8, 14], [1912, 7, 2, false]],
  [[1943, 4, 8], [1943, 3, 4, false]],
  [[1916, 5, 11], [1916, 4, 10, false]],
  [[1998, 12, 16], [1998, 10, 28, false]],
  [[1976, 4, 3], [1976, 3, 4, false]],
  [[1910, 9, 9], [1910, 8, 6, false]],
  [[2048, 6, 11], [2048, 5, 1, false]],
  [[2001, 7, 17], [2001, 5, 27, false]],
  [[1922, 4, 19], [1922, 3, 23, false]],
  [[1940, 2, 21], [1940, 1, 14, false]],
  [[2013, 3, 27], [2013, 2, 16, false]],
  [[2012, 8, 30], [2012, 7, 13, false]],
  [[2004, 9, 9], [2004, 7, 25, false]],
  [[1911, 3, 9], [1911, 2, 9, false]],
  [[2003, 8, 20], [2003, 7, 23, false]],
  [[2005, 2, 23], [2005, 1, 15, false]],
  [[1971, 4, 5], [1971, 3, 10, false]],
  [[1908, 12, 24], [1908, 12, 2, false]],
  [[1939, 10, 2], [1939, 8, 20, false]],
  [[1908, 6, 10], [1908, 5, 12, false]],
  [[1999, 12, 19], [1999, 11, 12, false]],
  [[1923, 12, 24], [1923, 11, 17, false]],
  [[1952, 1, 18], [1951, 12, 22, false]],
  [[1975, 4, 16], [1975, 3, 5, false]],
  [[1925, 12, 19], [1925, 11, 4, false]],
  [[1997, 2, 5], [1996, 12, 28, false]],
  [[1921, 3, 21], [1921, 2, 12, false]],
];

let failed = 0;
for (const [[y, m, d], want] of CASES) {
  const l = L.toLunar(y, m, d);
  const got = l && [l.year, l.month, l.day, l.leap];
  const back = l && L.toSolar(l.year, l.month, l.day, l.leap);
  const ok = got && got.join() === want.join() && back.year === y && back.month === m && back.day === d;
  if (!ok) failed++;
  console.log(ok ? "ok  " : "FAIL", [y, m, d].join("-"), got ? got.join(" ") : "null", ok ? "" : "want " + want.join(" "));
}
// 없는 날짜
const NONE = [L.toLunar(1900, 1, 30), L.toLunar(2026, 2, 30), L.toSolar(2026, 1, 1, true), L.toSolar(2026, 11, 31, false)];
NONE.forEach((v, i) => {
  if (v) {
    failed++;
    console.log("FAIL invalid case", i, v);
  }
});
if (L.dayGanji(2000, 1, 1).name !== "무오" || L.monthGanji(2026, 11, false).name !== "경자") {
  failed++;
  console.log("FAIL ganji");
}
process.exit(failed ? 1 : 0);
