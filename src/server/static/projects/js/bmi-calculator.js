(function () {
  "use strict";

  const formatter = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 1 });
  const heightInput = document.getElementById("bmi-height");
  const weightInput = document.getElementById("bmi-weight");
  const result = document.getElementById("bmi-result");
  const range = document.getElementById("bmi-range");

  function calculate() {
    const heightCm = Number(heightInput.value);
    const weightKg = Number(weightInput.value);
    if (
      !Number.isFinite(heightCm) || heightCm < 50 || heightCm > 250 ||
      !Number.isFinite(weightKg) || weightKg < 10 || weightKg > 400
    ) {
      result.textContent = "키(50~250cm)와 몸무게(10~400kg)를 입력하세요.";
      result.classList.add("is-error");
      range.textContent = "";
      return;
    }

    const heightM = heightCm / 100;
    const bmi = weightKg / (heightM * heightM);
    let category;
    if (bmi < 18.5) category = "저체중";
    else if (bmi < 23) category = "정상";
    else if (bmi < 25) category = "비만 전단계";
    else if (bmi < 30) category = "1단계 비만";
    else if (bmi < 35) category = "2단계 비만";
    else category = "3단계 비만";

    result.replaceChildren(document.createTextNode("BMI " + formatter.format(bmi)));
    const label = document.createElement("small");
    label.textContent = category;
    result.appendChild(label);
    result.classList.remove("is-error");

    const minWeight = 18.5 * heightM * heightM;
    const maxWeight = 23 * heightM * heightM;
    range.textContent =
      "성인 정상 BMI(18.5 이상 23 미만) 참고 체중: " +
      formatter.format(minWeight) + "~" + formatter.format(maxWeight) + "kg";
  }

  heightInput.addEventListener("input", calculate);
  weightInput.addEventListener("input", calculate);
  calculate();
})();
