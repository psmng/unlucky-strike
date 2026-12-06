(function () {
  "use strict";

  // 양도소득세(소득세법 제89조, 제95조, 제103조, 제104조)와 지방소득세(10%).
  // 2027년 양도분: 2026-12-02 국회 의결 개정안(공포 전) 반영. 조문이 확정되면 다시 확인합니다.
  //  - 조정대상지역 다주택 중과 가산: 2026.5.10~ +20/+30%p, 2027년 +5/+10, 2028년 +10/+15, 2029년~ +20/+30.
  //  - 1세대 1주택 10년 이상 거주, 양도가액 30억 이하: 기본공제 250만 → 2,500만(2027년 양도분부터).
  //  - 장기보유특별공제는 2027년 양도분까지 현행(표1 최대 30%, 1주택 표2 최대 80%), 2028년부터 개편.
  const BRACKETS = [
    [14000000, 0.06, 0],
    [50000000, 0.15, 1260000],
    [88000000, 0.24, 5760000],
    [150000000, 0.35, 15440000],
    [300000000, 0.38, 19940000],
    [500000000, 0.40, 25940000],
    [1000000000, 0.42, 35940000],
    [Infinity, 0.45, 65940000]
  ];
  const HIGH_PRICE = 1200000000;

  function basicTax(base, surcharge) {
    if (base <= 0) return 0;
    const [, rate, deduction] = BRACKETS.find(b => base <= b[0]);
    return base * (rate + surcharge) - deduction;
  }

  // 만 보유(거주) 연수: 취득일부터 양도일까지 꽉 찬 해 수.
  function fullYears(from, to) {
    let years = to.getFullYear() - from.getFullYear();
    if (to.getMonth() < from.getMonth() || (to.getMonth() === from.getMonth() && to.getDate() < from.getDate())) years -= 1;
    return Math.max(years, 0);
  }

  // 조정대상지역 다주택 중과 가산세율(%p). houses: 2 또는 3(3주택 이상).
  function surchargeRate(houses, saleDate) {
    if (houses < 2) return 0;
    const y = saleDate.getFullYear();
    const two = houses === 2;
    if (y === 2026) return saleDate >= new Date(2026, 4, 10) ? (two ? 0.2 : 0.3) : 0;
    if (y === 2027) return two ? 0.05 : 0.1;
    if (y === 2028) return two ? 0.1 : 0.15;
    if (y > 2028) return two ? 0.2 : 0.3;
    return 0;
  }

  function longTermRate(input, holdYears) {
    if (holdYears < 3) return 0;
    if (input.oneHouse && input.liveYears >= 2) {
      const hold = Math.min(holdYears, 10) * 0.04;
      const live = Math.min(input.liveYears, 10) * 0.04;
      return { rate: hold + live, table: "1세대 1주택 (보유 " + Math.min(holdYears, 10) * 4 + "% + 거주 " + Math.min(input.liveYears, 10) * 4 + "%)" };
    }
    return { rate: Math.min(0.06 + (holdYears - 3) * 0.02, 0.3), table: "일반 (보유 연 2%, 최대 30%)" };
  }

  function calculate(input) {
    const holdYears = fullYears(input.acquired, input.sold);
    const gain = input.salePrice - input.cost - input.expenses;
    const r = { holdYears, gain, exempt: false, taxableGain: 0, longTerm: 0, longTermTable: "", basicDeduction: 0,
      base: 0, rateText: "", tax: 0, localTax: 0, total: 0, surcharge: 0, note: "" };
    if (gain <= 0) { r.note = "양도차익이 없어 낼 세금이 없습니다."; return r; }
    const isHouse = input.asset === "house";
    const oneHouse = isHouse && input.oneHouse;
    if (oneHouse && holdYears >= 2 && input.salePrice <= HIGH_PRICE) {
      r.exempt = true;
      r.note = "1세대 1주택 비과세: 양도가액 12억 원 이하라 양도세가 없습니다.";
      return r;
    }
    let taxableGain = gain;
    if (oneHouse && holdYears >= 2) taxableGain = Math.floor(gain * (input.salePrice - HIGH_PRICE) / input.salePrice);
    r.taxableGain = taxableGain;

    const houses = isHouse && !oneHouse && input.adjusted ? input.houses : 1;
    const surcharge = surchargeRate(houses, input.sold);
    r.surcharge = surcharge;
    // 중과 대상은 장기보유특별공제를 받지 못합니다(제95조 제2항 단서).
    const lt = surcharge > 0 ? 0 : longTermRate({ oneHouse, liveYears: input.liveYears }, holdYears);
    r.longTerm = lt ? Math.floor(taxableGain * lt.rate) : 0;
    r.longTermTable = lt ? lt.table : surcharge > 0 ? "중과 대상이라 적용 안 됨" : "보유 3년 미만이라 없음";
    const saleYear = input.sold.getFullYear();
    const bigDeduction = oneHouse && saleYear >= 2027 && input.liveYears >= 10 && input.salePrice <= 3000000000;
    const income = taxableGain - r.longTerm;
    r.basicDeduction = Math.min(Math.max(income, 0), bigDeduction ? 25000000 : 2500000);
    r.base = Math.max(income - r.basicDeduction, 0);

    // 단기 보유 세율과 (기본세율 + 중과) 중 큰 세액.
    let shortRate = 0;
    if (holdYears < 1) shortRate = isHouse ? 0.7 : 0.5;
    else if (holdYears < 2) shortRate = isHouse ? 0.6 : 0.4;
    const progressive = basicTax(r.base, surcharge);
    const flat = r.base * shortRate;
    if (shortRate && flat >= progressive) {
      r.tax = Math.floor(flat);
      r.rateText = "단기 보유 " + Math.round(shortRate * 100) + "%";
    } else {
      r.tax = Math.floor(progressive);
      const bracket = BRACKETS.find(b => r.base <= b[0]);
      r.rateText = "기본세율 " + Math.round(bracket[1] * 100) + "%" + (surcharge ? " + 중과 " + Math.round(surcharge * 100) + "%p" : "");
    }
    r.tax = Math.floor(r.tax / 10) * 10;
    r.localTax = Math.floor(r.tax * 0.1 / 10) * 10;
    r.total = r.tax + r.localTax;
    return r;
  }

  if (typeof module !== "undefined" && module.exports) {
    module.exports = { calculate, basicTax, fullYears, surchargeRate };
    return;
  }

  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const $ = id => document.getElementById(id);
  const fields = ["cgt-asset", "cgt-sale", "cgt-cost", "cgt-expenses", "cgt-acquired", "cgt-sold", "cgt-one-house",
    "cgt-live", "cgt-houses", "cgt-adjusted"];
  const outputs = ["cgt-hold", "cgt-gain", "cgt-taxable-gain", "cgt-long-term", "cgt-deduction", "cgt-base", "cgt-rate",
    "cgt-tax", "cgt-local", "cgt-total"];
  const parseDate = v => (v ? new Date(v + "T00:00:00") : null);

  function render() {
    const asset = $("cgt-asset").value;
    const oneHouse = asset === "house" && $("cgt-one-house").checked;
    $("cgt-house-fields").hidden = asset !== "house";
    $("cgt-multi-fields").hidden = asset !== "house" || oneHouse;
    const input = {
      asset,
      salePrice: Number($("cgt-sale").value),
      cost: Number($("cgt-cost").value),
      expenses: Number($("cgt-expenses").value || 0),
      acquired: parseDate($("cgt-acquired").value),
      sold: parseDate($("cgt-sold").value),
      oneHouse,
      liveYears: Math.max(0, Math.floor(Number($("cgt-live").value || 0))),
      houses: Number($("cgt-houses").value),
      adjusted: $("cgt-adjusted").checked
    };
    let error = "";
    if (![input.salePrice, input.cost, input.expenses].every(Number.isFinite) || input.salePrice <= 0 || input.cost < 0 || input.expenses < 0) {
      error = "양도가액은 0보다 크게, 취득가액과 필요경비는 0 이상으로 입력하세요.";
    } else if (!input.acquired || !input.sold || input.sold <= input.acquired) {
      error = "양도일은 취득일보다 뒤여야 합니다.";
    }
    $("cgt-error").textContent = error;
    if (error) {
      outputs.forEach(id => { $(id).textContent = "-"; });
      $("cgt-note").textContent = "";
      return;
    }
    const r = calculate(input);
    $("cgt-hold").textContent = r.holdYears + "년";
    $("cgt-gain").textContent = won.format(r.gain) + "원";
    $("cgt-taxable-gain").textContent = r.exempt ? "비과세" : won.format(r.taxableGain) + "원";
    $("cgt-long-term").textContent = r.longTerm ? "-" + won.format(r.longTerm) + "원 · " + r.longTermTable : r.longTermTable || "-";
    $("cgt-deduction").textContent = r.basicDeduction ? "-" + won.format(r.basicDeduction) + "원" : "-";
    $("cgt-base").textContent = won.format(r.base) + "원";
    $("cgt-rate").textContent = r.rateText || "-";
    $("cgt-tax").textContent = won.format(r.tax) + "원";
    $("cgt-local").textContent = won.format(r.localTax) + "원";
    $("cgt-total").textContent = won.format(r.total) + "원";
    $("cgt-note").textContent = r.note;
  }

  fields.forEach(id => {
    $(id).addEventListener("input", render);
    $(id).addEventListener("change", render);
  });
  render();

  let tracked = false;
  ["cgt-sale", "cgt-cost"].forEach(id => $(id).addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "capital-gains-tax-calculator", action: "calculate" });
  }));
})();
