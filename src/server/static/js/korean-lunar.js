/* 한국 음력 ↔ 양력 변환 (음력 1900~2050년).
 * DATA: 해마다 8글자(36진수) = 음력 1월 1일의 1900-01-01부터 날 수(4) + 윤달(1, 0 = 없음)
 *       + 달 길이 비트(3, i번째 달이 30일이면 1, 윤달도 순서대로 셈).
 * scripts/lunar/lunar_table.py가 천문 계산으로 만들고 check_table.py로 한국천문연구원(KASI) 자료와
 * 1900~2050년 모든 날짜를 맞춰 봤습니다. src/lunar.rs도 이 DATA를 그대로 읽습니다. */
(function (root) {
  "use strict";
  var DATA = "000u84ia00bi01g200lc02w500v754ei015u018r01fo023f01pj447q0207012i02a1028p02jw24lu02uk01g2034e65d103f2027903ow021703yq53ob049e023x04j9012i04t32295053r02ax05dm75ea05oa02oi05y402lh067y557106im01ue06sg00j9072a44a507cz01ck07mt02p507wo25ua087c02vm08h662li08rt010n091n021j09bi53p209m6025609w101ck0a5v32w90agj01ft0aqd74gj0b1102370bav010r0bkp621n0bvd01v10c5802960cf345ec0cpr02as0czl02890d9f258z0dk302390dtx746j0e4l010t0eef023x0eoa548a0eyy02pe0f8t02p00fin35s90ftb02mi0g3585910gdt023a0gnn011y0gxh62450h8502510hi001ci0hru42w50i2i02w50icd02tm0im732hi0iwu023f0j6p747q0jhd012i0jr7028p0k1254lu0kbq01g20klk01et0kve44ej0l6202170lfw83or0lqk00j10m0e012j0ma962950mkx02p50mus02oi0n4m45d10nfa02lh0np4a5710nzs021i0o9m00ja0ojg64a50ou501ck0p3z02p50pdu55ua0poi02vm0pyc02li0q86321i0qit021j0qso83p20r3c028q0rd701ck0rn152x50rxp01ft0s7j01ar0shd446f0ss1010r0t1v021n0tbq247u0tme00oa0tw875ed0u6x02as0ugr02890uql558z0v1902390vb3010t0vkx321p0vvl023x0w5g94a20wg4015e0wpy02p10wzt55sa0xah02mi0xkb02390xu5446l0y4t011y0yen02450yoi24a20yz601ci0z9062w50zjo02w50ztj02tm103d52hi10e002hn10nv012210xp3251118d029511i8b4lu11sw01g2122q027912ck64ej12n8021712x200x7136w512313hk012l13rf0295141a25ea14by02oi14ls75r914wg02lh156a021915g4543115qs00ja160m014l16ah32p5";
  var FIRST = 1900, LAST = 2050;
  var DAY_MS = 86400000, EPOCH = Date.UTC(1900, 0, 1);
  var STEMS = "갑을병정무기경신임계", BRANCHES = "자축인묘진사오미신유술해";
  var STEMS_HANJA = "甲乙丙丁戊己庚辛壬癸", BRANCHES_HANJA = "子丑寅卯辰巳午未申酉戌亥";
  var ANIMALS = ["쥐", "소", "호랑이", "토끼", "용", "뱀", "말", "양", "원숭이", "닭", "개", "돼지"];
  var COLORS = ["푸른", "붉은", "누런", "흰", "검은"];

  function yearInfo(y) {
    if (y < FIRST || y > LAST) return null;
    var c = DATA.substr((y - FIRST) * 8, 8);
    return { start: parseInt(c.slice(0, 4), 36), leap: parseInt(c.charAt(4), 36), bits: parseInt(c.slice(5), 36) };
  }

  // 음력 y년의 달 목록: { month, leap, days, start(1900-01-01부터 날 수) }
  function months(y) {
    var info = yearInfo(y);
    if (!info) return null;
    var out = [], n = info.leap ? 13 : 12, num = 0, start = info.start;
    for (var i = 0; i < n; i++) {
      var leap = info.leap > 0 && i === info.leap;
      if (!leap) num++;
      var days = (info.bits >> i) & 1 ? 30 : 29;
      out.push({ month: num, leap: leap, days: days, start: start });
      start += days;
    }
    return out;
  }

  function dayNumber(y, m, d) {
    var t = Date.UTC(y, m - 1, d), dt = new Date(t);
    if (dt.getUTCFullYear() !== y || dt.getUTCMonth() !== m - 1 || dt.getUTCDate() !== d) return null;
    return Math.round((t - EPOCH) / DAY_MS);
  }

  function fromDayNumber(n) {
    var dt = new Date(EPOCH + n * DAY_MS);
    return { year: dt.getUTCFullYear(), month: dt.getUTCMonth() + 1, day: dt.getUTCDate(), weekday: dt.getUTCDay() };
  }

  // 양력 → 음력. 범위 밖이거나 없는 날짜면 null.
  function toLunar(y, m, d) {
    var n = dayNumber(y, m, d);
    if (n === null) return null;
    for (var ly = Math.min(y, LAST); ly >= Math.max(y - 1, FIRST); ly--) {
      var ms = months(ly);
      if (n < ms[0].start) continue;
      for (var i = 0; i < ms.length; i++) {
        if (n < ms[i].start + ms[i].days) {
          return { year: ly, month: ms[i].month, day: n - ms[i].start + 1, leap: ms[i].leap, monthDays: ms[i].days };
        }
      }
      return null;
    }
    return null;
  }

  // 음력 → 양력. 그 해에 없는 윤달이나 30일이면 null.
  function toSolar(y, m, d, leap) {
    var ms = months(y);
    if (!ms) return null;
    for (var i = 0; i < ms.length; i++) {
      if (ms[i].month === m && ms[i].leap === !!leap) {
        if (d < 1 || d > ms[i].days) return null;
        return fromDayNumber(ms[i].start + d - 1);
      }
    }
    return null;
  }

  function leapMonth(y) {
    var info = yearInfo(y);
    return info ? info.leap : 0;
  }

  function ganji(i) {
    return { name: STEMS.charAt(i % 10) + BRANCHES.charAt(i % 12), hanja: STEMS_HANJA.charAt(i % 10) + BRANCHES_HANJA.charAt(i % 12) };
  }

  // 해의 간지와 띠 (음력 해 기준이면 음력 연도를, 사주처럼 입춘 기준이면 그 연도를 넣음)
  function yearGanji(y) {
    var i = ((y - 4) % 60 + 60) % 60, g = ganji(i);
    g.animal = ANIMALS[i % 12];
    g.label = COLORS[Math.floor((i % 10) / 2)] + " " + g.animal + "띠";
    return g;
  }

  // 음력 달의 월건(정월 = 인월). 윤달은 월건이 없어 null.
  function monthGanji(y, m, leap) {
    if (leap) return null;
    var first = ((((y - 4) % 10) + 10) % 5) * 2 + 2; // 갑·기년 정월 = 병인
    var s = (first + m - 1) % 10, b = (m + 1) % 12;
    return { name: STEMS.charAt(s) + BRANCHES.charAt(b), hanja: STEMS_HANJA.charAt(s) + BRANCHES_HANJA.charAt(b) };
  }

  function dayGanji(y, m, d) {
    var n = dayNumber(y, m, d);
    if (n === null) return null;
    // 1900-01-01 = 갑술일(index 10)
    return ganji(((n + 10) % 60 + 60) % 60);
  }

  root.KoreanLunar = {
    FIRST: FIRST,
    LAST: LAST,
    months: months,
    leapMonth: leapMonth,
    toLunar: toLunar,
    toSolar: toSolar,
    yearGanji: yearGanji,
    monthGanji: monthGanji,
    dayGanji: dayGanji
  };
})(typeof window !== "undefined" ? window : globalThis);
