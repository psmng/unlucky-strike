(function () {
  "use strict";

  const formatter = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const fields = ["loan-principal", "loan-rate", "loan-years", "loan-method"];
  const resultIds = ["loan-monthly", "loan-total", "loan-interest"];
  const error = document.getElementById("loan-error");
  const monthlyLabel = document.getElementById("loan-monthly-label");
  const detail = document.getElementById("loan-detail");

  function won(value) {
    return formatter.format(Math.round(value)) + "원";
  }

  // Monthly compounding with rate = annual rate / 12, as Korean banks quote it.
  function schedule(method, principal, monthlyRate, months) {
    if (method === "equal-principal") {
      const principalPart = principal / months;
      const first = principalPart + principal * monthlyRate;
      const last = principalPart + principalPart * monthlyRate;
      const interest = principal * monthlyRate * (months + 1) / 2;
      return {
        label: "첫 달 상환금",
        monthly: first,
        interest,
        detail: "매달 원금 " + won(principalPart) + "을 갚고 이자가 줄어, 마지막 달에는 " + won(last) + "을 냅니다."
      };
    }
    if (method === "bullet") {
      const interest = principal * monthlyRate * months;
      return {
        label: "월 이자",
        monthly: principal * monthlyRate,
        interest,
        detail: "기간 동안 이자만 내고, 마지막 달에 원금 " + won(principal) + "을 한 번에 갚습니다."
      };
    }
    const payment = monthlyRate === 0
      ? principal / months
      : principal * monthlyRate / (1 - Math.pow(1 + monthlyRate, -months));
    return {
      label: "월 상환금",
      monthly: payment,
      interest: payment * months - principal,
      detail: "매달 같은 금액을 냅니다. 초반에는 이자 비중이 크고 갈수록 원금 비중이 커집니다."
    };
  }

  function calculate() {
    const principal = Number(document.getElementById("loan-principal").value);
    const annualRate = Number(document.getElementById("loan-rate").value);
    const years = Number(document.getElementById("loan-years").value);
    const method = document.getElementById("loan-method").value;
    const invalid = !Number.isFinite(principal) || principal <= 0 ||
      !Number.isFinite(annualRate) || annualRate < 0 || annualRate > 100 ||
      !Number.isInteger(years) || years < 1 || years > 100;

    if (invalid) {
      error.textContent = "대출 금액은 0보다 크게, 이자율은 0~100%, 기간은 1~100년의 정수로 입력하세요.";
      resultIds.forEach(id => {
        const element = document.getElementById(id);
        element.textContent = "-";
        element.classList.add("is-error");
      });
      detail.textContent = "";
      return;
    }

    error.textContent = "";
    const result = schedule(method, principal, annualRate / 100 / 12, years * 12);
    monthlyLabel.textContent = result.label;
    const values = {
      "loan-monthly": result.monthly,
      "loan-total": principal + result.interest,
      "loan-interest": result.interest
    };
    Object.entries(values).forEach(([id, value]) => {
      const element = document.getElementById(id);
      element.textContent = won(value);
      element.classList.remove("is-error");
    });
    detail.textContent = result.detail;
  }

  fields.forEach(id => {
    const element = document.getElementById(id);
    element.addEventListener("input", calculate);
    element.addEventListener("change", calculate);
  });
  calculate();
})();
