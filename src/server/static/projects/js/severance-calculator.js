(function () {
  "use strict";

  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const num = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 2 });
  const $ = id => document.getElementById(id);
  const DAY = 86400000;

  function parseDate(value) {
    const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
    return match ? Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3])) : NaN;
  }

  // 퇴직일 전날부터 거슬러 3개월(달력 기준)의 시작일.
  function threeMonthsBefore(time) {
    const date = new Date(time);
    const year = date.getUTCFullYear();
    const month = date.getUTCMonth() - 3;
    const lastDay = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
    return Date.UTC(year, month, Math.min(date.getUTCDate(), lastDay));
  }

  function render() {
    const start = parseDate($("severance-start").value);
    const end = parseDate($("severance-end").value);
    const monthly = Number($("severance-monthly").value);
    const bonus = Number($("severance-bonus").value || 0);
    const leave = Number($("severance-leave").value || 0);
    const ids = ["severance-days", "severance-period-days", "severance-wage-total", "severance-daily", "severance-amount"];
    const clear = message => {
      $("severance-error").textContent = message;
      ids.forEach(id => { $(id).textContent = "-"; });
    };
    if (!Number.isFinite(start) || !Number.isFinite(end)) return clear("입사일과 퇴직일을 선택하세요.");
    if (end <= start) return clear("퇴직일은 입사일보다 뒤여야 합니다.");
    if (!Number.isFinite(monthly) || monthly <= 0 || !Number.isFinite(bonus) || bonus < 0 || !Number.isFinite(leave) || leave < 0) {
      return clear("월 급여는 0보다 크게, 상여금과 연차수당은 0 이상으로 입력하세요.");
    }

    const days = Math.round((end - start) / DAY);
    const periodDays = Math.round((end - threeMonthsBefore(end)) / DAY);
    const wageTotal = monthly * 3 + bonus * 3 / 12 + leave * 3 / 12;
    const daily = wageTotal / periodDays;
    const amount = daily * 30 * days / 365;

    $("severance-days").textContent = won.format(days) + "일";
    $("severance-period-days").textContent = periodDays + "일";
    $("severance-wage-total").textContent = won.format(Math.round(wageTotal)) + "원";
    $("severance-daily").textContent = num.format(Math.floor(daily * 100) / 100) + "원";
    if (days < 365) {
      $("severance-error").textContent = "계속근로기간이 1년 미만이면 법정 퇴직금 지급 대상이 아닙니다. 참고용 금액만 표시합니다.";
    } else {
      $("severance-error").textContent = "";
    }
    $("severance-amount").textContent = won.format(Math.floor(amount)) + "원";

    window.dataLayer = window.dataLayer || [];
    if (!render.tracked) {
      render.tracked = true;
      window.dataLayer.push({ event: "tool_use", tool: "severance-calculator", action: "calculate" });
    }
  }

  ["severance-start", "severance-end", "severance-monthly", "severance-bonus", "severance-leave"].forEach(id => {
    $(id).addEventListener("input", render);
    $(id).addEventListener("change", render);
  });
})();
