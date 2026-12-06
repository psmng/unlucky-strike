(function () {
  "use strict";

  const won = new Intl.NumberFormat("ko-KR");
  const DAY = 86400000;
  let tracked = false;

  function parseDate(id) {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(document.getElementById(id).value);
    return m ? new Date(Date.UTC(+m[1], +m[2] - 1, +m[3])) : null;
  }

  function read(id) {
    const raw = document.getElementById(id).value.trim();
    if (!raw) return 0;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 ? v : null;
  }

  function addYears(d, n) {
    const out = new Date(Date.UTC(d.getUTCFullYear() + n, d.getUTCMonth(), d.getUTCDate()));
    // Feb 29 + n years in a common year: use Feb 28.
    if (out.getUTCDate() !== d.getUTCDate()) out.setUTCDate(0);
    return out;
  }

  function fmtDate(d) {
    return d.getUTCFullYear() + "년 " + (d.getUTCMonth() + 1) + "월 " + d.getUTCDate() + "일";
  }

  function set(id, text) {
    document.getElementById(id).textContent = text;
  }

  function clear() {
    ["pf-period", "pf-remaining", "pf-base", "pf-fee", "pf-free"].forEach(id => set(id, "-"));
  }

  function update(event) {
    const start = parseDate("pf-start"), end = parseDate("pf-end"), pay = parseDate("pf-date");
    const amount = read("pf-amount"), rate = read("pf-rate"), original = read("pf-original");
    const error = document.getElementById("pf-error");
    if (!start || !end || !pay) {
      clear();
      error.textContent = "대출 실행일, 만기일, 상환 예정일을 모두 선택하세요.";
      return;
    }
    if (amount === null || rate === null || original === null) {
      clear();
      error.textContent = "금액과 수수료율은 0 이상으로 입력하세요.";
      return;
    }
    if (end <= start || pay < start) {
      clear();
      error.textContent = "만기일은 실행일 뒤, 상환일은 실행일 이후여야 합니다.";
      return;
    }
    error.textContent = "";

    const cap = addYears(start, 3);
    const periodEnd = end < cap ? end : cap;
    const periodDays = Math.round((periodEnd - start) / DAY);
    const remaining = Math.max(Math.round((periodEnd - pay) / DAY), 0);
    const exempt = original > 0 ? Math.floor(original * 0.1) : 0;
    const base = Math.max(amount - exempt, 0);
    const fee = Math.floor(base * rate / 100 * remaining / periodDays);

    set("pf-period", won.format(periodDays) + "일 (" + fmtDate(start) + " ~ " + fmtDate(periodEnd) + ")");
    set("pf-remaining", won.format(remaining) + "일");
    set("pf-base", won.format(base) + "원" + (exempt ? " (연 10% 면제 " + won.format(exempt) + "원 차감)" : ""));
    set("pf-fee", won.format(fee) + "원");
    set("pf-free", remaining === 0 ? "이미 면제 기간입니다" : fmtDate(periodEnd) + "부터 수수료 없음");
    if (event && !tracked && window.dataLayer) {
      tracked = true;
      window.dataLayer.push({ event: "tool_use", tool: "prepayment-fee-calculator", action: "calculate" });
    }
  }

  const today = new Date();
  const pad = n => String(n).padStart(2, "0");
  document.getElementById("pf-date").value =
    today.getFullYear() + "-" + pad(today.getMonth() + 1) + "-" + pad(today.getDate());
  ["pf-start", "pf-end", "pf-date", "pf-amount", "pf-rate", "pf-original"].forEach(id =>
    document.getElementById(id).addEventListener("input", update));
  update();
})();
