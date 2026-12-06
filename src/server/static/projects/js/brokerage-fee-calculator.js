(function () {
  "use strict";

  // 주택 중개보수 상한(공인중개사법 시행규칙 별표 1, 2021.10.19 시행). [금액 미만, 상한요율 %, 한도액].
  const HOUSE = {
    sale: [[50000000, 0.6, 250000], [200000000, 0.5, 800000], [900000000, 0.4, null],
      [1200000000, 0.5, null], [1500000000, 0.6, null], [Infinity, 0.7, null]],
    lease: [[50000000, 0.5, 200000], [100000000, 0.4, 300000], [600000000, 0.3, null],
      [1200000000, 0.4, null], [1500000000, 0.5, null], [Infinity, 0.6, null]]
  };

  // 월세 거래금액: 보증금 + 월세 × 100, 그 값이 5천만 원 미만이면 보증금 + 월세 × 70.
  function dealAmount(type, price, deposit, rent) {
    if (type !== "monthly") return price;
    const amount = deposit + rent * 100;
    return amount < 50000000 ? deposit + rent * 70 : amount;
  }

  function calculate(input) {
    const amount = dealAmount(input.type, input.price, input.deposit, input.rent);
    const sale = input.type === "sale";
    let rate;
    let cap = null;
    if (input.kind === "house") {
      const row = HOUSE[sale ? "sale" : "lease"].find(r => amount < r[0]);
      rate = row[1];
      cap = row[2];
    } else if (input.kind === "officetel") {
      rate = sale ? 0.5 : 0.4;
    } else {
      rate = 0.9;
    }
    let fee = Math.floor(amount * rate / 100);
    if (cap !== null) fee = Math.min(fee, cap);
    const vat = input.vat ? Math.floor(fee * 0.1) : 0;
    return { amount, rate, cap, fee, vat, total: fee + vat };
  }

  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const $ = id => document.getElementById(id);

  function render() {
    const input = {
      kind: $("fee-kind").value,
      type: $("fee-type").value,
      price: Number($("fee-price").value),
      deposit: Number($("fee-deposit").value || 0),
      rent: Number($("fee-rent").value || 0),
      vat: $("fee-vat").checked
    };
    const monthly = input.type === "monthly";
    $("fee-price-field").hidden = monthly;
    $("fee-deposit-field").hidden = !monthly;
    $("fee-rent-field").hidden = !monthly;
    $("fee-price-label").textContent = input.type === "sale" ? "매매가 (원)" : "전세 보증금 (원)";
    const ids = ["fee-amount", "fee-rate", "fee-cap", "fee-fee", "fee-vat-amount", "fee-total"];
    const invalid = monthly
      ? !Number.isFinite(input.deposit) || input.deposit < 0 || !Number.isFinite(input.rent) || input.rent <= 0
      : !Number.isFinite(input.price) || input.price <= 0;
    $("fee-error").textContent = invalid ? (monthly ? "보증금은 0 이상, 월세는 0보다 크게 입력하세요." : "거래 금액을 0보다 크게 입력하세요.") : "";
    if (invalid) {
      ids.forEach(id => { $(id).textContent = "-"; });
      return;
    }
    const r = calculate(input);
    $("fee-amount").textContent = won.format(r.amount) + "원";
    $("fee-rate").textContent = r.rate + "%" + (input.kind === "other" ? " 이내에서 협의" : "");
    $("fee-cap").textContent = r.cap === null ? "없음" : won.format(r.cap) + "원";
    $("fee-fee").textContent = won.format(r.fee) + "원";
    $("fee-vat-amount").textContent = input.vat ? won.format(r.vat) + "원" : "포함 안 함";
    $("fee-total").textContent = won.format(r.total) + "원";
  }

  ["fee-kind", "fee-type", "fee-price", "fee-deposit", "fee-rent", "fee-vat"].forEach(id => {
    $(id).addEventListener("input", render);
    $(id).addEventListener("change", render);
  });
  render();

  let tracked = false;
  ["fee-price", "fee-deposit", "fee-rent"].forEach(id => $(id).addEventListener("change", () => {
    if (tracked) return;
    tracked = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "brokerage-fee-calculator", action: "calculate" });
  }));
})();
