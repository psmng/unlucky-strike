(function () {
  "use strict";

  const MINIMUM_WAGE = { 2026: 10320, 2027: 10700 };
  const WEEKS_PER_MONTH = 365 / 7 / 12;
  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const num = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 1 });
  const $ = id => document.getElementById(id);

  function render() {
    const year = $("hourly-year").value;
    const wage = Number($("hourly-wage").value);
    const hours = Number($("hourly-hours").value);
    const ids = ["hourly-holiday-hours", "hourly-holiday-pay", "hourly-weekly", "hourly-month-hours", "hourly-monthly", "hourly-annual"];
    const invalid = !Number.isFinite(wage) || wage <= 0 || !Number.isFinite(hours) || hours <= 0 || hours > 52;
    $("hourly-error").textContent = invalid ? "시급은 0보다 크게, 주 근무시간은 0~52시간으로 입력하세요." : "";
    if (invalid) {
      ids.forEach(id => { $(id).textContent = "-"; });
      $("hourly-check").textContent = "";
      return;
    }

    // 주 15시간 이상이면 주휴수당 대상. 주휴시간 = 주 소정근로시간 ÷ 40 × 8 (최대 8시간).
    const holidayHours = hours >= 15 ? Math.min(hours, 40) / 40 * 8 : 0;
    const regularHours = Math.min(hours, 40);
    const overtime = Math.max(0, hours - 40);
    const weekly = (regularHours + holidayHours) * wage + overtime * wage * 1.5;
    const monthHours = Math.round((regularHours + holidayHours) * WEEKS_PER_MONTH);
    const monthly = monthHours * wage + Math.round(overtime * WEEKS_PER_MONTH * 10) / 10 * wage * 1.5;

    $("hourly-holiday-hours").textContent = num.format(holidayHours) + "시간";
    $("hourly-holiday-pay").textContent = won.format(Math.round(holidayHours * wage)) + "원";
    $("hourly-weekly").textContent = won.format(Math.round(weekly)) + "원";
    $("hourly-month-hours").textContent = monthHours + "시간";
    $("hourly-monthly").textContent = won.format(Math.round(monthly)) + "원";
    $("hourly-annual").textContent = won.format(Math.round(monthly) * 12) + "원";

    const minimum = MINIMUM_WAGE[year];
    $("hourly-check").textContent = wage < minimum
      ? year + "년 최저임금(시급 " + won.format(minimum) + "원)보다 " + won.format(minimum - wage) + "원 낮습니다."
      : year + "년 최저임금(시급 " + won.format(minimum) + "원) 이상입니다.";
    $("hourly-check").classList.toggle("is-error", wage < minimum);
  }

  // 월급·연봉 → 시급: 월 유급시간 = (주 소정근로 + 주휴) × 4.345주, 반올림(주 40시간이면 209시간).
  function renderReverse() {
    const kind = $("reverse-kind").value;
    const amount = Number($("reverse-amount").value);
    const hours = Number($("reverse-hours").value);
    const invalid = !Number.isFinite(amount) || amount <= 0 || !Number.isFinite(hours) || hours < 15 || hours > 40;
    $("reverse-error").textContent = invalid ? "금액은 0보다 크게, 주 근무시간은 15~40시간으로 입력하세요." : "";
    if (invalid) {
      $("reverse-month-hours").textContent = "-";
      $("reverse-wage").textContent = "-";
      $("reverse-check").textContent = "";
      return;
    }
    const monthHours = Math.round((hours + hours / 40 * 8) * WEEKS_PER_MONTH);
    const monthly = kind === "year" ? amount / 12 : amount;
    const wage = monthly / monthHours;
    $("reverse-month-hours").textContent = monthHours + "시간";
    $("reverse-wage").textContent = won.format(Math.round(wage)) + "원";
    const year = $("hourly-year").value;
    const minimum = MINIMUM_WAGE[year];
    $("reverse-check").textContent = wage < minimum
      ? year + "년 최저시급 " + won.format(minimum) + "원보다 낮습니다. 최저 월급은 " + won.format(minimum * monthHours) + "원입니다."
      : year + "년 최저시급 " + won.format(minimum) + "원 이상입니다.";
    $("reverse-check").classList.toggle("is-error", wage < minimum);
  }

  $("hourly-year").addEventListener("change", () => {
    $("hourly-wage").value = MINIMUM_WAGE[$("hourly-year").value];
    render();
    renderReverse();
  });
  ["reverse-kind", "reverse-amount", "reverse-hours"].forEach(id => {
    $(id).addEventListener("input", renderReverse);
    $(id).addEventListener("change", renderReverse);
  });
  $("reverse-kind").addEventListener("change", () => {
    $("reverse-amount").value = $("reverse-kind").value === "year" ? 30000000 : 2500000;
    renderReverse();
  });
  ["hourly-wage", "hourly-hours"].forEach(id => $(id).addEventListener("input", render));
  if (new Date().getFullYear() >= 2027) {
    $("hourly-year").value = "2027";
    $("hourly-wage").value = MINIMUM_WAGE[2027];
  }
  render();
  renderReverse();

  let tracked = false;
  $("hourly-hours").addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "hourly-wage-calculator", action: "calculate" });
  });
})();
