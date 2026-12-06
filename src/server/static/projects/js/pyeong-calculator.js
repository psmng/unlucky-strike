(function () {
  "use strict";

  const PYEONG = 400 / 121; // m2 per pyeong
  const fmt = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 2 });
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
    window.dataLayer.push({ event: "tool_use", tool: "pyeong-calculator", action: "convert" });
  }

  function m2ToPyeong(event) {
    const m2 = read("py-m2");
    if (m2 === null) return show("py-m2-result", "0 이상의 면적을 입력하세요.", "", true);
    show("py-m2-result", fmt.format(m2 / PYEONG) + "평", fmt.format(m2) + "㎡", false);
    track(event);
  }

  function pyeongToM2(event) {
    const p = read("py-pyeong");
    if (p === null) return show("py-pyeong-result", "0 이상의 평수를 입력하세요.", "", true);
    show("py-pyeong-result", fmt.format(p * PYEONG) + "㎡", fmt.format(p) + "평", false);
    track(event);
  }

  function typeAndRatio(event) {
    const exclusive = read("py-exclusive"), supply = read("py-supply");
    if (exclusive === null || supply === null || supply === 0) {
      return show("py-type-result", "전용면적과 공급면적을 입력하세요.", "", true);
    }
    if (exclusive > supply) {
      return show("py-type-result", "공급면적은 전용면적보다 커야 합니다.", "", true);
    }
    show(
      "py-type-result",
      Math.round(supply / PYEONG) + "평형",
      "전용 " + fmt.format(exclusive / PYEONG) + "평 · 공급 " + fmt.format(supply / PYEONG) + "평 · 전용률 " +
        fmt.format(exclusive / supply * 100) + "%",
      false
    );
    track(event);
  }

  document.getElementById("py-m2").addEventListener("input", m2ToPyeong);
  document.getElementById("py-pyeong").addEventListener("input", pyeongToM2);
  ["py-exclusive", "py-supply"].forEach(id => document.getElementById(id).addEventListener("input", typeAndRatio));
  m2ToPyeong();
  pyeongToM2();
  typeAndRatio();
})();
