(function () {
  "use strict";

  const num = new Intl.NumberFormat("ko-KR");
  const ZODIAC = ["원숭이", "닭", "개", "돼지", "쥐", "소", "호랑이", "토끼", "용", "뱀", "말", "양"];
  // [last day (MMDD) of the sign, name], in calendar order.
  const STARS = [
    [119, "염소자리"], [218, "물병자리"], [320, "물고기자리"], [419, "양자리"], [520, "황소자리"],
    [621, "쌍둥이자리"], [722, "게자리"], [822, "사자자리"], [922, "처녀자리"], [1022, "천칭자리"],
    [1122, "전갈자리"], [1221, "사수자리"], [1231, "염소자리"]
  ];

  function parseDate(value) {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
    if (!m) return null;
    const d = new Date(Date.UTC(+m[1], +m[2] - 1, +m[3]));
    return Number.isNaN(d.getTime()) ? null : d;
  }

  function isLeap(y) {
    return (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
  }

  // Birthday in year y; Feb 29 births have it on Mar 1 in common years.
  function birthdayIn(birth, y) {
    const m = birth.getUTCMonth(), d = birth.getUTCDate();
    if (m === 1 && d === 29 && !isLeap(y)) return new Date(Date.UTC(y, 2, 1));
    return new Date(Date.UTC(y, m, d));
  }

  function fullAge(birth, base) {
    const y = base.getUTCFullYear();
    let age = y - birth.getUTCFullYear();
    if (base < birthdayIn(birth, y)) age -= 1;
    return age;
  }

  function pensionAge(year) {
    if (year <= 1952) return 60;
    if (year <= 1956) return 61;
    if (year <= 1960) return 62;
    if (year <= 1964) return 63;
    if (year <= 1968) return 64;
    return 65;
  }

  function starSign(birth) {
    const mmdd = (birth.getUTCMonth() + 1) * 100 + birth.getUTCDate();
    return STARS.find(([end]) => mmdd <= end)[1];
  }

  function fmt(d) {
    return d.getUTCFullYear() + "년 " + (d.getUTCMonth() + 1) + "월 " + d.getUTCDate() + "일";
  }

  function set(id, text) {
    document.getElementById(id).textContent = text;
  }

  function update(event) {
    const birth = parseDate(document.getElementById("age-birth").value);
    const base = parseDate(document.getElementById("age-base").value);
    const error = document.getElementById("age-error");
    if (!birth || !base) {
      error.textContent = "생년월일과 기준일을 선택하세요.";
      return;
    }
    if (birth > base) {
      error.textContent = "생년월일이 기준일보다 늦습니다.";
      return;
    }
    error.textContent = "";
    const by = birth.getUTCFullYear(), y = base.getUTCFullYear();
    set("age-full", "만 " + fullAge(birth, base) + "세");
    set("age-year", (y - by) + "세");
    set("age-korean", (y - by + 1) + "세");
    set("age-sign", ZODIAC[by % 12] + "띠 · " + starSign(birth));

    let next = birthdayIn(birth, y);
    if (next <= base) next = birthdayIn(birth, y + 1);
    const daysLeft = Math.round((next - base) / 86400000);
    const sameDay = birthdayIn(birth, y).getTime() === base.getTime();
    set("age-next", sameDay ? "오늘이 생일입니다! (만 " + fullAge(birth, base) + "세)"
      : fmt(next) + " (D-" + daysLeft + ", 만 " + fullAge(birth, next) + "세)");
    const lived = Math.round((base - birth) / 86400000) + 1;
    set("age-days", num.format(lived) + "일째");
    set("age-school", (by + 7) + "년 3월");
    const pa = pensionAge(by);
    set("age-pension", (by + pa) + "년 (만 " + pa + "세)");
    if (event && window.dataLayer) window.dataLayer.push({ event: "tool_use", tool: "age-calculator", action: "calculate" });
  }

  const today = new Date();
  const pad = n => String(n).padStart(2, "0");
  document.getElementById("age-base").value =
    today.getFullYear() + "-" + pad(today.getMonth() + 1) + "-" + pad(today.getDate());
  ["age-birth", "age-base"].forEach(id => document.getElementById(id).addEventListener("change", update));
  update();
})();
