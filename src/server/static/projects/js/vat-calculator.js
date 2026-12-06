(function () {
  "use strict";

  const won = new Intl.NumberFormat("ko-KR");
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

  function track(event) {
    if (!event || tracked || !window.dataLayer) return;
    tracked = true;
    window.dataLayer.push({ event: "tool_use", tool: "vat-calculator", action: "calculate" });
  }

  function fromSupply(event) {
    const supply = read("vat-supply");
    if (supply === null) return show("vat-supply-result", "0 이상의 금액을 입력하세요.", "", true);
    const vat = Math.floor(supply * 0.1);
    show("vat-supply-result", won.format(supply + vat) + "원", "부가세 " + won.format(vat) + "원", false);
    track(event);
  }

  function fromTotal(event) {
    const total = read("vat-total");
    if (total === null) return show("vat-total-result", "0 이상의 금액을 입력하세요.", "", true);
    const supply = Math.round(total / 1.1);
    show("vat-total-result", "공급가액 " + won.format(supply) + "원", "부가세 " + won.format(total - supply) + "원", false);
    track(event);
  }

  function general(event) {
    const sales = read("vat-sales"), purchase = read("vat-purchase");
    if (sales === null || purchase === null) return show("vat-general-result", "0 이상의 금액을 입력하세요.", "", true);
    const tax = Math.floor(sales * 0.1) - Math.floor(purchase * 0.1);
    show(
      "vat-general-result",
      (tax >= 0 ? "납부 " : "환급 ") + won.format(Math.abs(tax)) + "원",
      "매출세액 " + won.format(Math.floor(sales * 0.1)) + "원 − 매입세액 " + won.format(Math.floor(purchase * 0.1)) + "원",
      false
    );
    track(event);
  }

  function simple(event) {
    const rate = Number(document.getElementById("simple-industry").value) / 100;
    const sales = read("simple-sales"), purchase = read("simple-purchase");
    const note = document.getElementById("simple-note");
    if (sales === null || purchase === null) {
      note.textContent = "0 이상의 금액을 입력하세요.";
      return;
    }
    const gross = Math.floor(sales * rate * 0.1);
    const credit = Math.floor(purchase * 0.005);
    const net = Math.max(gross - credit, 0);
    document.getElementById("simple-gross").textContent = won.format(gross) + "원";
    document.getElementById("simple-credit").textContent = "−" + won.format(Math.min(credit, gross)) + "원";
    if (sales < 48000000) {
      document.getElementById("simple-net").textContent = "0원 (납부 면제)";
      note.textContent = "1년 매출이 4,800만 원 미만이면 납부의무가 면제됩니다. 신고는 해야 합니다.";
    } else {
      document.getElementById("simple-net").textContent = won.format(net) + "원";
      note.textContent = credit > gross ? "공제액은 납부세액을 넘을 수 없고, 간이과세자는 환급받지 않습니다." : "";
    }
    track(event);
  }

  document.getElementById("vat-supply").addEventListener("input", fromSupply);
  document.getElementById("vat-total").addEventListener("input", fromTotal);
  ["vat-sales", "vat-purchase"].forEach(id => document.getElementById(id).addEventListener("input", general));
  ["simple-industry", "simple-sales", "simple-purchase"].forEach(id =>
    document.getElementById(id).addEventListener("input", simple));
  fromSupply();
  fromTotal();
  general();
  simple();
})();
