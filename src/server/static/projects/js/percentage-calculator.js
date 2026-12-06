(function () {
  "use strict";

  const formatter = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 2 });
  const currencyFormatter = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });

  function readNumber(id) {
    const raw = document.getElementById(id).value.trim();
    if (!raw) return null;
    const value = Number(raw);
    return Number.isFinite(value) ? value : null;
  }

  function showResult(id, message, detail, isError) {
    const result = document.getElementById(id);
    result.replaceChildren(document.createTextNode(message));
    if (detail) {
      const hint = document.createElement("small");
      hint.textContent = detail;
      result.appendChild(hint);
    }
    result.classList.toggle("is-error", Boolean(isError));
  }

  function updatePercent() {
    const amount = readNumber("percent-amount");
    const rate = readNumber("percent-rate");
    if (amount === null || rate === null || amount < 0 || rate < 0) {
      showResult("percent-result", "0 이상의 금액과 비율을 입력하세요.", "", true);
      return;
    }
    showResult(
      "percent-result",
      formatter.format(amount * rate / 100),
      formatter.format(amount) + "의 " + formatter.format(rate) + "%",
      false
    );
  }

  function updateDiscount() {
    const price = readNumber("discount-price");
    const rate = readNumber("discount-rate");
    if (price === null || rate === null || price < 0 || rate < 0 || rate > 100) {
      showResult("discount-result", "정가와 0~100% 할인율을 입력하세요.", "", true);
      return;
    }
    const savings = price * rate / 100;
    showResult(
      "discount-result",
      currencyFormatter.format(price - savings) + "원",
      currencyFormatter.format(savings) + "원 할인",
      false
    );
  }

  function updateChange() {
    const before = readNumber("change-before");
    const after = readNumber("change-after");
    if (before === null || after === null || before < 0 || after < 0) {
      showResult("change-result", "0 이상의 이전 금액과 현재 금액을 입력하세요.", "", true);
      return;
    }
    if (before === 0) {
      showResult("change-result", "이전 금액은 0보다 커야 계산할 수 있습니다.", "", true);
      return;
    }

    const rate = (after - before) / before * 100;
    const direction = rate > 0 ? "상승" : rate < 0 ? "하락" : "변동 없음";
    const sign = rate > 0 ? "+" : "";
    showResult(
      "change-result",
      sign + formatter.format(rate) + "%",
      direction + " · " + currencyFormatter.format(after - before) + "원",
      false
    );
  }

  ["percent-amount", "percent-rate"].forEach(id =>
    document.getElementById(id).addEventListener("input", updatePercent)
  );
  ["discount-price", "discount-rate"].forEach(id =>
    document.getElementById(id).addEventListener("input", updateDiscount)
  );
  ["change-before", "change-after"].forEach(id =>
    document.getElementById(id).addEventListener("input", updateChange)
  );

  updatePercent();
  updateDiscount();
  updateChange();
})();
