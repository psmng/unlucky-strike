(function () {
  "use strict";

  const categories = {
    area: {
      units: [
        { name: "평", symbol: "평", factor: 400 / 121 },
        { name: "제곱미터", symbol: "㎡", factor: 1 },
        { name: "제곱피트", symbol: "ft²", factor: 0.09290304 },
        { name: "헥타르", symbol: "ha", factor: 10000 },
        { name: "에이커", symbol: "acre", factor: 4046.8564224 }
      ]
    },
    length: {
      units: [
        { name: "밀리미터", symbol: "mm", factor: 0.001 },
        { name: "센티미터", symbol: "cm", factor: 0.01 },
        { name: "미터", symbol: "m", factor: 1 },
        { name: "킬로미터", symbol: "km", factor: 1000 },
        { name: "인치", symbol: "in", factor: 0.0254 },
        { name: "피트", symbol: "ft", factor: 0.3048 },
        { name: "야드", symbol: "yd", factor: 0.9144 },
        { name: "마일", symbol: "mi", factor: 1609.344 }
      ]
    },
    mass: {
      units: [
        { name: "밀리그램", symbol: "mg", factor: 0.001 },
        { name: "그램", symbol: "g", factor: 1 },
        { name: "킬로그램", symbol: "kg", factor: 1000 },
        { name: "미터톤", symbol: "t", factor: 1000000 },
        { name: "온스", symbol: "oz", factor: 28.349523125 },
        { name: "파운드", symbol: "lb", factor: 453.59237 }
      ]
    },
    volume: {
      units: [
        { name: "밀리리터", symbol: "mL", factor: 0.001 },
        { name: "리터", symbol: "L", factor: 1 },
        { name: "세제곱미터", symbol: "m³", factor: 1000 },
        { name: "세제곱센티미터", symbol: "cm³", factor: 0.001 },
        { name: "미국 갤런", symbol: "US gal", factor: 3.785411784 }
      ]
    },
    temperature: {
      units: [
        { name: "섭씨", symbol: "°C", toBase: value => value, fromBase: value => value },
        {
          name: "화씨",
          symbol: "°F",
          toBase: value => (value - 32) * 5 / 9,
          fromBase: value => value * 9 / 5 + 32
        },
        {
          name: "켈빈",
          symbol: "K",
          toBase: value => value - 273.15,
          fromBase: value => value + 273.15
        }
      ]
    },
    data: {
      units: [
        { name: "바이트", symbol: "B", factor: 1 },
        { name: "키비바이트", symbol: "KiB", factor: 1024 },
        { name: "메비바이트", symbol: "MiB", factor: 1024 ** 2 },
        { name: "기비바이트", symbol: "GiB", factor: 1024 ** 3 },
        { name: "테비바이트", symbol: "TiB", factor: 1024 ** 4 }
      ]
    }
  };

  const categoryInput = document.getElementById("unit-category");
  const valueInput = document.getElementById("unit-value");
  const fromInput = document.getElementById("unit-from");
  const toInput = document.getElementById("unit-to");
  const result = document.getElementById("unit-result");
  const formatter = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 8 });

  function showResult(message, isError) {
    result.replaceChildren(document.createTextNode(message));
    result.classList.toggle("is-error", Boolean(isError));
  }

  function populateUnits() {
    const units = categories[categoryInput.value].units;
    [fromInput, toInput].forEach(select => {
      select.replaceChildren(...units.map((unit, index) => {
        const option = document.createElement("option");
        option.value = String(index);
        option.textContent = unit.name + " (" + unit.symbol + ")";
        return option;
      }));
    });

    fromInput.value = "0";
    toInput.value = units.length > 1 ? "1" : "0";
    updateResult();
  }

  function updateResult() {
    const rawValue = valueInput.value.trim();
    if (!rawValue) {
      showResult("변환할 값을 입력하세요.", true);
      return;
    }

    const value = Number(rawValue);
    if (!Number.isFinite(value)) {
      showResult("유효한 숫자를 입력하세요.", true);
      return;
    }

    const category = categories[categoryInput.value];
    if (categoryInput.value !== "temperature" && value < 0) {
      showResult("온도 외 단위는 0 이상의 값을 입력하세요.", true);
      return;
    }

    const from = category.units[Number(fromInput.value)];
    const to = category.units[Number(toInput.value)];
    const baseValue = from.toBase
      ? from.toBase(value)
      : value * from.factor;
    if (categoryInput.value === "temperature" && baseValue < -273.15) {
      showResult("온도는 절대영도(-273.15°C)보다 낮을 수 없습니다.", true);
      return;
    }
    const converted = to.fromBase
      ? to.fromBase(baseValue)
      : baseValue / to.factor;
    if (!Number.isFinite(converted)) {
      showResult("변환 결과가 너무 큽니다.", true);
      return;
    }

    showResult(formatter.format(converted) + " " + to.symbol);
  }

  categoryInput.addEventListener("change", populateUnits);
  valueInput.addEventListener("input", updateResult);
  fromInput.addEventListener("change", updateResult);
  toInput.addEventListener("change", updateResult);
  document.getElementById("unit-swap").addEventListener("click", () => {
    const previousFrom = fromInput.value;
    fromInput.value = toInput.value;
    toInput.value = previousFrom;
    updateResult();
  });

  populateUnits();
})();
