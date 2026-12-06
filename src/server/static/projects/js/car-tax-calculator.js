(function () {
  "use strict";

  // 자동차세(지방세법 제127조, 제128조, 시행령 제122조·제125조)와 지방교육세(제151조, 30%).
  // 비영업용 승용: 1,000cc 이하 80원, 1,600cc 이하 140원, 초과 200원/cc.
  // 영업용 승용: 1,000·1,600cc 이하 18원, 2,000·2,500cc 이하 19원, 초과 24원/cc.
  // 그 밖의 승용(전기·수소): 비영업 10만 원, 영업 2만 원. 지방교육세는 비영업용 승용(전기차 포함)에만 붙습니다.
  // 연납 공제율: 시행령 제125조 5%(2026년 기준). 바뀌면 PREPAY_RATE를 갱신합니다.
  const PREPAY_RATE = 0.05;
  const EDUCATION_RATE = 0.3;

  function perCc(kind, cc) {
    if (kind === "private") return cc <= 1000 ? 80 : cc <= 1600 ? 140 : 200;
    return cc <= 1600 ? 18 : cc <= 2500 ? 19 : 24;
  }

  function annualBase(kind, cc) {
    if (kind === "ev") return 100000;
    if (kind === "ev-business") return 20000;
    return cc * perCc(kind, cc);
  }

  // 차령(시행령 제122조): 상반기 등록은 과세연도 - 등록연도 + 1,
  // 하반기 등록은 제1기분만 과세연도 - 등록연도.
  function carAge(taxYear, regYear, secondHalfReg, half) {
    const age = taxYear - regYear + 1 - (secondHalfReg && half === 1 ? 1 : 0);
    return Math.max(age, 1);
  }

  // 비영업용 승용(배기량 과세)만 차령 3년부터 해마다 5%, 12년 이상 50% 경감.
  function ageReduction(age) {
    const n = Math.min(Math.max(age, 2), 12);
    return (n - 2) * 0.05;
  }

  const floor10 = v => Math.floor(v / 10) * 10;
  const isLeap = y => (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;

  function calculate(input) {
    const base = annualBase(input.kind, input.cc);
    const reducible = input.kind === "private";
    const halves = [1, 2].map(half => {
      const age = carAge(input.taxYear, input.regYear, input.secondHalfReg, half);
      const reduction = reducible ? ageReduction(age) : 0;
      return { age, reduction, tax: floor10(base / 2 * (1 - reduction)) };
    });
    const withEducation = input.kind === "private" || input.kind === "ev";
    const education = tax => (withEducation ? floor10(tax * EDUCATION_RATE) : 0);
    const h1 = halves[0].tax;
    const h2 = halves[1].tax;
    const annual = h1 + h2;
    const yearDays = isLeap(input.taxYear) ? 366 : 365;
    // 납부기한 다음 날부터 12월 31일까지 일수: 1월 → 2/1부터, 3월 → 4/1부터, 9월 → 10/1부터.
    const febDays = isLeap(input.taxYear) ? 29 : 28;
    const fromFeb = yearDays - 31;
    const fromApr = yearDays - 31 - febDays - 31;
    const plans = [
      { month: 1, label: "1월 연납", pay: floor10(annual - annual * fromFeb / yearDays * PREPAY_RATE), whole: true },
      { month: 3, label: "3월 연납", pay: floor10(annual - annual * fromApr / yearDays * PREPAY_RATE), whole: true },
      { month: 6, label: "6월 연납 (1기분 + 2기분)", pay: floor10(h2 - h2 * PREPAY_RATE), whole: false },
      { month: 9, label: "9월 연납 (2기분)", pay: floor10(h2 - h2 * 92 / 184 * PREPAY_RATE), whole: false }
    ].map(p => {
      const tax = p.whole ? p.pay : h1 + p.pay;
      const edu = p.whole ? education(p.pay) : education(h1) + education(p.pay);
      return { month: p.month, label: p.label, tax, education: edu, total: tax + edu };
    });
    const normalTotal = annual + education(h1) + education(h2);
    plans.forEach(p => { p.saving = normalTotal - p.total; });
    return {
      base, halves, annual,
      h1Total: h1 + education(h1),
      h2Total: h2 + education(h2),
      education: education(h1) + education(h2),
      total: normalTotal,
      plans
    };
  }

  // Node(검증 스크립트)에서는 계산 함수만 내보냅니다.
  if (typeof module !== "undefined" && module.exports) {
    module.exports = { calculate, carAge, ageReduction };
    return;
  }

  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const pct = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const $ = id => document.getElementById(id);
  const fields = ["car-kind", "car-cc", "car-reg-year", "car-reg-half", "car-tax-year"];

  function render() {
    const kind = $("car-kind").value;
    const input = {
      kind,
      cc: Math.round(Number($("car-cc").value)),
      regYear: Number($("car-reg-year").value),
      secondHalfReg: $("car-reg-half").value === "2",
      taxYear: Number($("car-tax-year").value)
    };
    const electric = kind === "ev" || kind === "ev-business";
    $("car-cc-field").hidden = electric;
    const ids = ["car-base", "car-age", "car-annual", "car-education", "car-total", "car-h1", "car-h2"];
    let error = "";
    if (!electric && (!Number.isFinite(input.cc) || input.cc < 1 || input.cc > 20000)) error = "배기량을 1~20,000cc로 입력하세요.";
    else if (!Number.isFinite(input.regYear) || input.regYear < 1950 || input.regYear > input.taxYear) error = "최초 등록 연도는 과세 연도와 같거나 이전이어야 합니다.";
    $("car-error").textContent = error;
    const body = $("car-plans");
    if (error) {
      ids.forEach(id => { $(id).textContent = "-"; });
      body.textContent = "";
      return;
    }
    const r = calculate(input);
    $("car-base").textContent = won.format(r.base) + "원" + (electric ? " (정액)" : " (" + won.format(input.cc) + "cc × " + won.format(r.base / input.cc) + "원)");
    const [a, b] = r.halves;
    const ageText = h => h.age + "년차" + (h.reduction ? " · " + pct.format(h.reduction * 100) + "% 경감" : "");
    $("car-age").textContent = kind !== "private"
      ? "경감 없음 (배기량 과세 비영업용만)"
      : a.age === b.age ? ageText(a) : "1기 " + ageText(a) + " / 2기 " + ageText(b);
    $("car-annual").textContent = won.format(r.annual) + "원";
    $("car-education").textContent = kind === "private" || kind === "ev" ? won.format(r.education) + "원" : "없음 (영업용)";
    $("car-total").textContent = won.format(r.total) + "원";
    $("car-h1").textContent = won.format(r.h1Total) + "원";
    $("car-h2").textContent = won.format(r.h2Total) + "원";
    body.textContent = "";
    r.plans.forEach(p => {
      const tr = document.createElement("tr");
      [p.label, won.format(p.total) + "원", won.format(p.saving) + "원"].forEach((text, i) => {
        const cell = document.createElement(i === 0 ? "th" : "td");
        if (i === 0) cell.scope = "row"; else cell.className = "num";
        cell.textContent = text;
        tr.appendChild(cell);
      });
      body.appendChild(tr);
    });
  }

  const thisYear = new Date().getFullYear();
  const taxYear = $("car-tax-year");
  // 12월에는 다음 해 연납(1월)을 미리 계산하도록 다음 해를 기본값으로.
  const defaultYear = new Date().getMonth() === 11 ? thisYear + 1 : thisYear;
  if ([...taxYear.options].some(o => Number(o.value) === defaultYear)) taxYear.value = String(defaultYear);
  fields.forEach(id => {
    $(id).addEventListener("input", render);
    $(id).addEventListener("change", render);
  });
  render();

  let tracked = false;
  ["car-cc", "car-reg-year"].forEach(id => $(id).addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "car-tax-calculator", action: "calculate" });
  }));
})();
