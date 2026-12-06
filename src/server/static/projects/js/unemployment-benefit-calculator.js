(function () {
  "use strict";

  // 구직급여(실업급여) 1일 상한액과 최저임금(하한액 = 최저임금 × 80% × 1일 소정근로시간).
  // 2027년 상한액은 개편안(하한액의 103%)이 시행령에 반영되면 바꿉니다. 지금은 현행 68,100원.
  const YEARS = {
    2026: { cap: 68100, minimumWage: 10320 },
    2027: { cap: 68100, minimumWage: 10700 }
  };
  // 소정급여일수(고용보험법 별표 1): 가입기간 1년 미만, 1~3년, 3~5년, 5~10년, 10년 이상.
  const DAYS = {
    under50: [120, 150, 180, 210, 240],
    over50: [120, 180, 210, 240, 270]
  };
  const PERIOD_DAYS = 91; // 퇴직 전 3개월 일수(89~92일)의 평균에 가까운 값

  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const $ = id => document.getElementById(id);

  function calculate(input) {
    const year = YEARS[input.year];
    const averageDaily = input.monthly * 3 / PERIOD_DAYS;
    const raw = Math.floor(averageDaily * 0.6);
    const floor = Math.floor(year.minimumWage * 0.8 * input.hours);
    let daily = Math.min(raw, year.cap);
    let basis = raw > year.cap ? "상한액 적용" : "평균임금의 60%";
    // 하한액이 상한액보다 크면 하한액을 지급합니다(고용보험법 제46조 제2항).
    if (daily < floor) {
      daily = floor;
      basis = "하한액 적용";
    }
    const days = DAYS[input.older ? "over50" : "under50"][input.period];
    return { averageDaily, raw, floor, cap: year.cap, daily, basis, days, monthly: daily * 30, total: daily * days };
  }

  function render() {
    const input = {
      year: Number($("ub-year").value),
      monthly: Number($("ub-monthly").value),
      hours: Number($("ub-hours").value),
      period: Number($("ub-period").value),
      older: $("ub-older").checked
    };
    const ids = ["ub-average", "ub-raw", "ub-floor", "ub-daily", "ub-days", "ub-month", "ub-total"];
    const invalid = !Number.isFinite(input.monthly) || input.monthly <= 0 || input.monthly > 1000000000 ||
      !Number.isFinite(input.hours) || input.hours < 1 || input.hours > 8;
    $("ub-error").textContent = invalid ? "월 급여는 0보다 크게, 하루 근로시간은 1~8시간으로 입력하세요." : "";
    if (invalid) {
      ids.forEach(id => { $(id).textContent = "-"; });
      return;
    }
    const r = calculate(input);
    $("ub-average").textContent = won.format(Math.floor(r.averageDaily)) + "원";
    $("ub-raw").textContent = won.format(r.raw) + "원";
    $("ub-floor").textContent = won.format(r.floor) + "원 / " + won.format(r.cap) + "원";
    $("ub-daily").textContent = won.format(r.daily) + "원 (" + r.basis + ")";
    $("ub-days").textContent = r.days + "일";
    $("ub-month").textContent = won.format(r.monthly) + "원";
    $("ub-total").textContent = won.format(r.total) + "원";
  }

  ["ub-year", "ub-monthly", "ub-hours", "ub-period", "ub-older"].forEach(id => {
    $(id).addEventListener("input", render);
    $(id).addEventListener("change", render);
  });
  if (new Date().getFullYear() >= 2027) $("ub-year").value = "2027";
  render();

  let tracked = false;
  $("ub-monthly").addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "unemployment-benefit-calculator", action: "calculate" });
  });
})();
