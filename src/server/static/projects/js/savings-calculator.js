(function () {
  "use strict";

  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const $ = id => document.getElementById(id);

  function floor10(value) {
    return Math.floor(value / 10) * 10;
  }

  // 세전 이자. 적금은 매달 같은 날 넣고 만기까지 둔 경우로 계산합니다.
  function interest(kind, compounding, amount, annualRate, months) {
    const i = annualRate / 100 / 12;
    if (kind === "deposit") {
      return compounding === "monthly"
        ? amount * (Math.pow(1 + i, months) - 1)
        : amount * i * months;
    }
    if (compounding === "monthly") {
      if (i === 0) return 0;
      return amount * ((1 + i) * (Math.pow(1 + i, months) - 1) / i - months);
    }
    return amount * i * months * (months + 1) / 2;
  }

  // 이자소득세 14%와 그 10%인 지방소득세(합계 15.4%)를 각각 10원 미만 절사합니다.
  function tax(gross, taxType) {
    if (taxType === "exempt") return 0;
    const incomeTax = floor10(gross * 0.14);
    return incomeTax + floor10(incomeTax * 0.1);
  }

  function render() {
    const kind = $("savings-kind").value;
    const amount = Number($("savings-amount").value);
    const rate = Number($("savings-rate").value);
    const months = Number($("savings-months").value);
    const compounding = $("savings-compounding").value;
    const taxType = $("savings-tax").value;
    $("savings-amount-label").textContent = kind === "deposit" ? "예치 금액 (원)" : "월 납입액 (원)";
    const invalid = !Number.isFinite(amount) || amount <= 0 ||
      !Number.isFinite(rate) || rate < 0 || rate > 100 ||
      !Number.isInteger(months) || months < 1 || months > 600;
    $("savings-error").textContent = invalid ? "금액은 0보다 크게, 금리는 0~100%, 기간은 1~600개월의 정수로 입력하세요." : "";
    const ids = ["savings-principal", "savings-gross", "savings-tax-amount", "savings-net", "savings-total"];
    if (invalid) {
      ids.forEach(id => { $(id).textContent = "-"; });
      return;
    }
    const principal = kind === "deposit" ? amount : amount * months;
    const gross = Math.floor(interest(kind, compounding, amount, rate, months));
    const taxAmount = tax(gross, taxType);
    const values = {
      "savings-principal": principal,
      "savings-gross": gross,
      "savings-tax-amount": taxAmount,
      "savings-net": gross - taxAmount,
      "savings-total": principal + gross - taxAmount
    };
    Object.entries(values).forEach(([id, value]) => {
      $(id).textContent = won.format(Math.round(value)) + "원";
    });
  }

  ["savings-kind", "savings-amount", "savings-rate", "savings-months", "savings-compounding", "savings-tax"].forEach(id => {
    $(id).addEventListener("input", render);
    $(id).addEventListener("change", render);
  });
  render();

  let tracked = false;
  $("savings-amount").addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "savings-calculator", action: "calculate" });
  });
})();
