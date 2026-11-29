(function () {
  "use strict";

  const formatter = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const fields = ["loan-principal", "loan-rate", "loan-years"];
  const error = document.getElementById("loan-error");

  function calculate() {
    const principal = Number(document.getElementById("loan-principal").value);
    const annualRate = Number(document.getElementById("loan-rate").value);
    const years = Number(document.getElementById("loan-years").value);
    const invalid = !Number.isFinite(principal) || principal <= 0 ||
      !Number.isFinite(annualRate) || annualRate < 0 || annualRate > 100 ||
      !Number.isInteger(years) || years < 1 || years > 100;

    if (invalid) {
      error.textContent = "대출 금액은 0보다 크게, 이자율은 0~100%, 기간은 1~100년의 정수로 입력하세요.";
      ["loan-monthly", "loan-total", "loan-interest"].forEach(id => {
        const element = document.getElementById(id);
        element.textContent = "-";
        element.classList.add("is-error");
      });
      return;
    }

    error.textContent = "";
    const months = years * 12;
    const monthlyRate = annualRate / 100 / 12;
    const payment = monthlyRate === 0
      ? principal / months
      : principal * monthlyRate / (1 - Math.pow(1 + monthlyRate, -months));
    const total = payment * months;
    const interest = total - principal;
    const values = {
      "loan-monthly": payment,
      "loan-total": total,
      "loan-interest": interest
    };
    Object.entries(values).forEach(([id, value]) => {
      const element = document.getElementById(id);
      element.textContent = formatter.format(Math.round(value)) + "원";
      element.classList.remove("is-error");
    });
  }

  fields.forEach(id => document.getElementById(id).addEventListener("input", calculate));
  calculate();
})();
