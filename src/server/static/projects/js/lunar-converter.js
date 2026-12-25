(function () {
  "use strict";

  var L = window.KoreanLunar;
  var app = document.getElementById("lunar-app");
  if (!L || !app) return;

  var $ = function (id) { return document.getElementById(id); };
  var yearSel = $("lunar-year"), monthSel = $("lunar-month"), daySel = $("lunar-day");
  var leapBox = $("lunar-leap"), leapLabel = app.querySelector(".lunar-leap");
  var WEEK = ["일", "월", "화", "수", "목", "금", "토"];
  var todayParts = app.getAttribute("data-today").split("-").map(Number);
  var TODAY = Date.UTC(todayParts[0], todayParts[1] - 1, todayParts[2]);
  var START_YEAR = +app.getAttribute("data-year") || 0; // 연도별 음력 달력 페이지의 해
  var touched = false;

  function mode() {
    return app.querySelector("input[name=lunar-mode]:checked").value;
  }

  function option(value, text) {
    var o = document.createElement("option");
    o.value = value;
    o.textContent = text;
    return o;
  }

  function fill(sel, from, to, suffix, keep) {
    sel.textContent = "";
    for (var i = from; i <= to; i++) sel.appendChild(option(i, i + suffix));
    sel.value = Math.min(Math.max(keep, from), to);
  }

  function solarDays(y, m) {
    return new Date(Date.UTC(y, m, 0)).getUTCDate();
  }

  function lunarDays(y, m, leap) {
    var ms = L.months(y) || [];
    for (var i = 0; i < ms.length; i++) if (ms[i].month === m && ms[i].leap === leap) return ms[i].days;
    return 30;
  }

  function weekday(y, m, d) {
    return WEEK[new Date(Date.UTC(y, m - 1, d)).getUTCDay()];
  }

  function solarText(s) {
    return s.year + "년 " + s.month + "월 " + s.day + "일(" + weekday(s.year, s.month, s.day) + ")";
  }

  function lunarText(l) {
    return l.year + "년 " + (l.leap ? "윤" : "") + l.month + "월 " + l.day + "일";
  }

  function fromToday(s) {
    var diff = Math.round((Date.UTC(s.year, s.month - 1, s.day) - TODAY) / 86400000);
    if (diff === 0) return "오늘";
    return diff > 0 ? diff.toLocaleString("ko-KR") + "일 뒤" : (-diff).toLocaleString("ko-KR") + "일 전";
  }

  // 그 해 음력 m월 d일의 양력 날짜. 윤달은 평달로, 30일이 없으면 29일로.
  function anniversary(year, m, d) {
    var days = lunarDays(year, m, false);
    var day = Math.min(d, days);
    var s = L.toSolar(year, m, day, false);
    return s && { date: s, moved: day !== d };
  }

  // 입력 칸 맞추기: 모드별 연·월·일 범위와 윤달 체크
  function syncFields() {
    var y = +yearSel.value, m = +monthSel.value;
    var lunar = mode() === "lunar";
    var hasLeap = lunar && L.leapMonth(y) === m;
    leapLabel.hidden = !hasLeap;
    if (!hasLeap) leapBox.checked = false;
    $("lunar-leap-name").textContent = "윤" + m + "월";
    var max = lunar ? lunarDays(y, m, leapBox.checked) : solarDays(y, m);
    fill(daySel, 1, max, "일", +daySel.value || 1);
  }

  function setInputs(y, m, d, leap) {
    yearSel.value = y;
    monthSel.value = m;
    leapBox.checked = !!leap;
    syncFields();
    leapBox.checked = !!leap && !leapLabel.hidden;
    syncFields();
    daySel.value = d;
  }

  function row(label, value) {
    return "<div><dt>" + label + "</dt><dd>" + value + "</dd></div>";
  }

  function show(solar, lunar) {
    var y = L.yearGanji(lunar.year), mg = L.monthGanji(lunar.year, lunar.month, lunar.leap), dg = L.dayGanji(solar.year, solar.month, solar.day);
    var answer = mode() === "solar"
      ? "양력 " + solarText(solar) + " = <strong>음력 " + lunarText(lunar) + "</strong>"
      : "음력 " + lunarText(lunar) + " = <strong>양력 " + solarText(solar) + "</strong>";
    var monthDays = lunarDays(lunar.year, lunar.month, lunar.leap);
    $("lunar-result").innerHTML =
      "<p class=\"lunar-answer\">" + answer + "</p>" +
      "<dl class=\"loan-results\">" +
      row("간지 (년·월·일)", y.name + "년 " + (mg ? mg.name + "월 " : "윤달 ") + dg.name + "일") +
      row("한자", y.hanja + "年 " + (mg ? mg.hanja + "月 " : "") + dg.hanja + "日") +
      row("띠 (음력 해 기준)", y.label) +
      row("음력 " + (lunar.leap ? "윤" : "") + lunar.month + "월", (monthDays === 30 ? "큰달 30일" : "작은달 29일") + (lunar.leap ? ", 윤달" : "")) +
      row("오늘부터", fromToday(solar)) +
      "</dl>";
    showYearly(lunar);
  }

  function showYearly(lunar) {
    var body = $("lunar-yearly-body"), html = "", moved = false;
    var start = L.toLunar(todayParts[0], todayParts[1], todayParts[2]);
    var first = start ? start.year : todayParts[0];
    for (var y = first; y < first + 10 && y <= L.LAST; y++) {
      var a = anniversary(y, lunar.month, lunar.day);
      if (!a) continue;
      var diff = Math.round((Date.UTC(a.date.year, a.date.month - 1, a.date.day) - TODAY) / 86400000);
      if (a.moved) moved = true;
      html += "<tr" + (diff < 0 ? " class=\"muted\"" : "") + "><th scope=\"row\">" + y + "년</th><td>" +
        a.date.year + "년 " + a.date.month + "월 " + a.date.day + "일(" + weekday(a.date.year, a.date.month, a.date.day) + ")" + (a.moved ? " *" : "") +
        "</td><td>" + (diff < 0 ? "지남" : diff === 0 ? "오늘" : "D-" + diff) + "</td></tr>";
    }
    body.innerHTML = html;
    $("lunar-yearly-title").textContent = "음력 " + lunar.month + "월 " + lunar.day + "일, 해마다 양력 날짜";
    var notes = [];
    if (lunar.leap) notes.push("윤달 날짜는 윤달이 없는 해가 많아 같은 숫자의 평달(" + lunar.month + "월) 기준으로 보여 드립니다.");
    if (moved) notes.push("* 그해 음력 " + lunar.month + "월이 29일까지라 29일로 표시했습니다.");
    $("lunar-yearly-note").textContent = notes.join(" ");
    $("lunar-yearly").hidden = !html;
  }

  function convert() {
    var y = +yearSel.value, m = +monthSel.value, d = +daySel.value, err = $("lunar-error");
    err.textContent = "";
    var solar, lunar;
    if (mode() === "solar") {
      solar = { year: y, month: m, day: d };
      lunar = L.toLunar(y, m, d);
      if (!lunar) {
        err.textContent = "양력 1900년 1월 31일부터 변환할 수 있습니다.";
        return;
      }
    } else {
      lunar = { year: y, month: m, day: d, leap: leapBox.checked };
      solar = L.toSolar(y, m, d, leapBox.checked);
      if (!solar) {
        err.textContent = "음력 " + y + "년 " + (leapBox.checked ? "윤" : "") + m + "월에는 " + d + "일이 없습니다.";
        return;
      }
    }
    show(solar, lunar);
    if (touched) {
      window.dataLayer = window.dataLayer || [];
      window.dataLayer.push({ event: "tool_use", tool: "lunar-converter", action: "convert" });
    }
  }

  // 모드를 바꾸면 지금 보고 있는 날을 다른 달력으로 옮겨 넣음
  app.querySelectorAll("input[name=lunar-mode]").forEach(function (radio) {
    radio.addEventListener("change", function () {
      var y = +yearSel.value, m = +monthSel.value, d = +daySel.value;
      var toLunar = mode() === "lunar";
      $("lunar-kind").textContent = toLunar ? "음력" : "양력";
      if (toLunar) {
        var l = L.toLunar(y, m, d);
        if (l) setInputs(l.year, l.month, l.day, l.leap);
        else syncFields();
      } else {
        var s = L.toSolar(y, m, d, leapBox.checked);
        if (s && s.year <= L.LAST) setInputs(s.year, s.month, s.day, false);
        else syncFields();
      }
      touched = true;
      convert();
    });
  });

  [yearSel, monthSel, leapBox].forEach(function (el) {
    el.addEventListener("change", function () {
      touched = true;
      syncFields();
      convert();
    });
  });
  daySel.addEventListener("change", function () {
    touched = true;
    convert();
  });

  // 처음 값: ?d=YYYY-MM-DD(양력) 또는 ?l=YYYY-MM-DD(&leap=1, 음력), 없으면 오늘.
  // 연도별 페이지는 그해 음력 1월 1일부터.
  fill(yearSel, L.FIRST, L.LAST, "년", todayParts[0]);
  fill(monthSel, 1, 12, "월", todayParts[1]);
  var params = new URLSearchParams(location.search);
  var pick = function (v) {
    var p = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(v || "");
    return p && +p[1] >= L.FIRST && +p[1] <= L.LAST && +p[2] >= 1 && +p[2] <= 12 && +p[3] >= 1 && +p[3] <= 31 ? [+p[1], +p[2], +p[3]] : null;
  };
  var solarStart = pick(params.get("d"));
  var lunarStart = pick(params.get("l")) || (START_YEAR && !solarStart ? [START_YEAR, 1, 1] : null);
  solarStart = solarStart || todayParts;
  if (lunarStart) {
    app.querySelector("input[value=lunar]").checked = true;
    $("lunar-kind").textContent = "음력";
    setInputs(lunarStart[0], lunarStart[1], Math.min(lunarStart[2], 30), params.get("leap") === "1");
  } else {
    setInputs(solarStart[0], solarStart[1], Math.min(solarStart[2], solarDays(solarStart[0], solarStart[1])), false);
  }
  convert();
})();
