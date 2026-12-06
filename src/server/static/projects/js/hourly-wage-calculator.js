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
    const ids = ["hourly-holiday-hours", "hourly-holiday-pay", "hourly-weekly", "hourly-month-hours", "hourly-monthly"];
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

    const minimum = MINIMUM_WAGE[year];
    $("hourly-check").textContent = wage < minimum
      ? year + "년 최저임금(시급 " + won.format(minimum) + "원)보다 " + won.format(minimum - wage) + "원 낮습니다."
      : year + "년 최저임금(시급 " + won.format(minimum) + "원) 이상입니다.";
    $("hourly-check").classList.toggle("is-error", wage < minimum);
  }

  $("hourly-year").addEventListener("change", () => {
    $("hourly-wage").value = MINIMUM_WAGE[$("hourly-year").value];
    render();
  });
  ["hourly-wage", "hourly-hours"].forEach(id => $(id).addEventListener("input", render));
  if (new Date().getFullYear() >= 2027) {
    $("hourly-year").value = "2027";
    $("hourly-wage").value = MINIMUM_WAGE[2027];
  }
  render();

  let tracked = false;
  $("hourly-hours").addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "hourly-wage-calculator", action: "calculate" });
  });
})();
