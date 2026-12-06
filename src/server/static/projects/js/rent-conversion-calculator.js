(function () {
  "use strict";

  const won = new Intl.NumberFormat("ko-KR");
  const pct = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 3 });
  const rateInput = document.getElementById("rc-rate");
  let rateEdited = false;
  let tracked = false;

  function read(id) {
    const raw = document.getElementById(id).value.trim();
    if (!raw) return null;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 ? v : null;
  }

  function show(id, main, detail, isError) {
    const out = document.getElementById(id);
    out.replaceChildren(document.createTextNode(main));
    if (detail) {
      const small = document.createElement("small");
      small.textContent = detail;
      out.appendChild(small);
    }
    out.classList.toggle("is-error", Boolean(isError));
  }

  // Statutory cap: housing min(10%, base + 2%p); commercial min(12%, base x 4.5).
  function legalCap() {
    const base = read("rc-base");
    if (base === null) return null;
    return document.getElementById("rc-type").value === "store"
      ? Math.min(12, base * 4.5)
      : Math.min(10, base + 2);
  }

  function update(event) {
    const cap = legalCap();
    if (cap !== null && !rateEdited) rateInput.value = Math.round(cap * 1000) / 1000;
    document.getElementById("rc-limit").textContent = cap === null ? "기준금리를 입력하세요."
      : "법정 전환율 상한: 연 " + pct.format(cap) + "%";
    const rate = read("rc-rate");
    if (rate === null || rate === 0) {
      ["rc-to-monthly", "rc-to-jeonse"].forEach(id => show(id, "전환율을 입력하세요.", "", true));
    } else {
      const jeonse = read("rc-jeonse"), newDeposit = read("rc-new-deposit");
      if (jeonse === null || newDeposit === null || newDeposit > jeonse) {
        show("rc-to-monthly", "바꿀 보증금은 현재 보증금 이하로 입력하세요.", "", true);
      } else {
        const monthly = Math.floor((jeonse - newDeposit) * rate / 100 / 12);
        show("rc-to-monthly", "월세 " + won.format(monthly) + "원",
          "보증금 " + won.format(newDeposit) + "원 / 전환 금액 " + won.format(jeonse - newDeposit) + "원", false);
      }
      const deposit = read("rc-deposit"), monthly = read("rc-monthly");
      if (deposit === null || monthly === null) {
        show("rc-to-jeonse", "보증금과 월세를 입력하세요.", "", true);
      } else {
        const converted = Math.round(deposit + monthly * 12 / (rate / 100));
        show("rc-to-jeonse", "전세 " + won.format(converted) + "원",
          "월세 " + won.format(monthly) + "원 → 보증금 " + won.format(converted - deposit) + "원", false);
      }
    }
    const aj = read("rc-a-jeonse"), ad = read("rc-a-deposit"), am = read("rc-a-monthly");
    if (aj === null || ad === null || am === null || aj <= ad) {
      show("rc-actual", "전세 보증금이 월세 보증금보다 커야 합니다.", "", true);
    } else {
      const actual = am * 12 / (aj - ad) * 100;
      const note = cap === null ? "" : actual > cap + 1e-9
        ? "법정 상한(" + pct.format(cap) + "%)보다 높습니다. 상한 적용 시 월세 " +
          won.format(Math.floor((aj - ad) * cap / 100 / 12)) + "원"
        : "법정 상한(" + pct.format(cap) + "%) 이내입니다.";
      show("rc-actual", "전환율 " + pct.format(actual) + "%", note, false);
    }
    if (event && !tracked && window.dataLayer) {
      tracked = true;
      window.dataLayer.push({ event: "tool_use", tool: "rent-conversion-calculator", action: "calculate" });
    }
  }

  rateInput.addEventListener("input", event => { rateEdited = rateInput.value.trim() !== ""; update(event); });
  ["rc-base", "rc-type"].forEach(id => document.getElementById(id).addEventListener("input", event => {
    rateEdited = false;
    update(event);
  }));
  ["rc-jeonse", "rc-new-deposit", "rc-deposit", "rc-monthly", "rc-a-jeonse", "rc-a-deposit", "rc-a-monthly"].forEach(id =>
    document.getElementById(id).addEventListener("input", update));
  update();
})();
