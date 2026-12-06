(function () {
  "use strict";

  const won = new Intl.NumberFormat("ko-KR");
  const results = document.getElementById("lotto-results");
  const error = document.getElementById("lotto-error");
  let lastText = "";

  function randomInt(max) {
    // Uniform integer in [0, max) without modulo bias.
    const buf = new Uint32Array(1);
    const limit = Math.floor(0x100000000 / max) * max;
    do { crypto.getRandomValues(buf); } while (buf[0] >= limit);
    return buf[0] % max;
  }

  function parseNumbers(id) {
    const raw = document.getElementById(id).value.trim();
    if (!raw) return [];
    const parts = raw.split(/[\s,]+/).filter(Boolean);
    const out = [];
    for (const part of parts) {
      const n = Number(part);
      if (!Number.isInteger(n) || n < 1 || n > 45) return null;
      if (!out.includes(n)) out.push(n);
    }
    return out;
  }

  function ballClass(n) {
    if (n <= 10) return "ball-1";
    if (n <= 20) return "ball-2";
    if (n <= 30) return "ball-3";
    if (n <= 40) return "ball-4";
    return "ball-5";
  }

  function pickGame(include, pool) {
    const picked = include.slice();
    const rest = pool.slice();
    while (picked.length < 6) {
      picked.push(rest.splice(randomInt(rest.length), 1)[0]);
    }
    return picked.sort((a, b) => a - b);
  }

  function draw() {
    const include = parseNumbers("lotto-include");
    const exclude = parseNumbers("lotto-exclude");
    if (include === null || exclude === null) {
      error.textContent = "번호는 1부터 45 사이 숫자를 쉼표로 구분해 입력하세요.";
      return;
    }
    if (include.length > 5) {
      error.textContent = "고정수는 5개까지 넣을 수 있습니다.";
      return;
    }
    if (include.some(n => exclude.includes(n))) {
      error.textContent = "같은 번호를 고정수와 제외수에 함께 넣을 수 없습니다.";
      return;
    }
    const pool = [];
    for (let n = 1; n <= 45; n++) {
      if (!include.includes(n) && !exclude.includes(n)) pool.push(n);
    }
    if (pool.length < 6 - include.length) {
      error.textContent = "제외수가 너무 많아 6개를 채울 수 없습니다.";
      return;
    }
    error.textContent = "";

    const games = Number(document.getElementById("lotto-games").value);
    const lines = [];
    results.replaceChildren();
    for (let g = 0; g < games; g++) {
      const numbers = pickGame(include, pool);
      const item = document.createElement("li");
      const label = document.createElement("span");
      label.className = "lotto-label";
      label.textContent = String.fromCharCode(65 + g);
      item.appendChild(label);
      numbers.forEach(n => {
        const ball = document.createElement("span");
        ball.className = "lotto-ball " + ballClass(n);
        ball.textContent = n;
        item.appendChild(ball);
      });
      results.appendChild(item);
      lines.push(String.fromCharCode(65 + g) + ": " + numbers.join(", "));
    }
    lastText = lines.join("\n");
    if (window.dataLayer) window.dataLayer.push({ event: "tool_use", tool: "lotto-number-generator", action: "draw" });
  }

  function copy() {
    if (!lastText) return;
    navigator.clipboard.writeText(lastText).then(
      () => { error.textContent = "번호를 복사했습니다."; },
      () => { error.textContent = "복사하지 못했습니다. 번호를 직접 선택해 복사하세요."; }
    );
  }

  // Lottery prize withholding: none up to 2,000,000 won; otherwise income tax 20%
  // up to 300,000,000 won and 30% above it (1,000 won ticket cost deducted),
  // plus local income tax of 10% of the income tax.
  function lottoTax(prize) {
    if (prize <= 2000000) return 0;
    const base = prize - 1000;
    const low = Math.min(base, 300000000);
    const high = Math.max(base - 300000000, 0);
    const income = Math.floor((low * 0.2 + high * 0.3) / 10) * 10;
    const local = Math.floor(income * 0.1 / 10) * 10;
    return income + local;
  }

  function updateTax() {
    const prize = Number(document.getElementById("lotto-prize").value);
    if (!Number.isFinite(prize) || prize < 0) {
      document.getElementById("lotto-tax").textContent = "-";
      document.getElementById("lotto-net").textContent = "-";
      return;
    }
    const tax = lottoTax(prize);
    document.getElementById("lotto-tax").textContent = won.format(tax) + "원";
    document.getElementById("lotto-net").textContent = won.format(prize - tax) + "원";
  }

  document.getElementById("lotto-draw").addEventListener("click", draw);
  document.getElementById("lotto-copy").addEventListener("click", copy);
  document.getElementById("lotto-prize").addEventListener("input", updateTax);
  draw();
  updateTax();
})();
