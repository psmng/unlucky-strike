(function () {
  "use strict";

  // 주택 유상취득 취득세(지방세법 제11조, 제13조의2)와 부가세목. 세율 단위는 %.
  // 표준세율: 6억 이하 1%, 6억~9억 (가액 × 2 / 3억 - 3)%, 9억 초과 3%.
  function standardRate(price) {
    if (price <= 600000000) return 1;
    if (price > 900000000) return 3;
    // 소수점 이하 다섯째 자리에서 반올림(비율 기준) → 1.67% 같은 값.
    return Math.round((price * 2 / 300000000 - 3) * 100) / 100;
  }

  // 취득 후 주택 수와 조정대상지역 여부에 따른 세율. 일시적 2주택은 1주택과 같습니다.
  function houseRate(price, houses, adjusted) {
    if (houses <= 1) return standardRate(price);
    if (houses === 2) return adjusted ? 8 : standardRate(price);
    if (houses === 3) return adjusted ? 12 : 8;
    return 12;
  }

  function calculate(input) {
    let rate;
    let education;
    let rural;
    if (input.kind === "other") {
      rate = 4;
      education = 0.4;
      rural = 0.2;
    } else {
      const houses = input.temporary && input.houses === 2 ? 1 : input.houses;
      rate = houseRate(input.price, houses, input.adjusted);
      const heavy = rate > 3;
      education = heavy ? 0.4 : rate * 0.1;
      rural = input.large ? (rate === 12 ? 1.0 : rate === 8 ? 0.6 : 0.2) : 0;
    }
    let tax = Math.floor(input.price * rate / 100);
    let relief = 0;
    if (input.kind === "house" && input.firstHome && input.houses === 1 && input.price <= 1200000000) {
      relief = Math.min(tax, 2000000);
    }
    const educationTax = Math.floor(input.price * education / 100);
    const ruralTax = Math.floor(input.price * rural / 100);
    tax -= relief;
    const total = tax + educationTax + ruralTax;
    return { rate, education, rural, tax, relief, educationTax, ruralTax, total, totalRate: total / input.price * 100 };
  }

  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const pct = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 2 });
  const $ = id => document.getElementById(id);

  function render() {
    const input = {
      kind: $("acq-kind").value,
      price: Number($("acq-price").value),
      houses: Number($("acq-houses").value),
      adjusted: $("acq-adjusted").checked,
      temporary: $("acq-temporary").checked,
      large: $("acq-large").checked,
      firstHome: $("acq-first").checked
    };
    const house = input.kind === "house";
    ["acq-house-fields"].forEach(id => { $(id).hidden = !house; });
    const ids = ["acq-rate", "acq-tax", "acq-relief", "acq-education", "acq-rural", "acq-total", "acq-total-rate"];
    const invalid = !Number.isFinite(input.price) || input.price <= 0 || input.price > 1e12;
    $("acq-error").textContent = invalid ? "취득가액을 0보다 크게 입력하세요." : "";
    if (invalid) {
      ids.forEach(id => { $(id).textContent = "-"; });
      return;
    }
    const r = calculate(input);
    $("acq-rate").textContent = pct.format(r.rate) + "%";
    $("acq-tax").textContent = won.format(r.tax) + "원";
    $("acq-relief").textContent = r.relief ? "-" + won.format(r.relief) + "원" : "없음";
    $("acq-education").textContent = won.format(r.educationTax) + "원 (" + pct.format(r.education) + "%)";
    $("acq-rural").textContent = r.ruralTax ? won.format(r.ruralTax) + "원 (" + pct.format(r.rural) + "%)" : "면제";
    $("acq-total").textContent = won.format(r.total) + "원";
    $("acq-total-rate").textContent = pct.format(r.totalRate) + "%";
  }

  ["acq-kind", "acq-price", "acq-houses", "acq-adjusted", "acq-temporary", "acq-large", "acq-first"].forEach(id => {
    $(id).addEventListener("input", render);
    $(id).addEventListener("change", render);
  });
  render();

  let tracked = false;
  $("acq-price").addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "acquisition-tax-calculator", action: "calculate" });
  });
})();
