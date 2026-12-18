(function () {
  "use strict";

  const won = new Intl.NumberFormat("ko-KR");
  const results = document.getElementById("lotto-results");
  const error = document.getElementById("lotto-error");
  const board = document.getElementById("lotto-board");
  const boardStatus = document.getElementById("lotto-board-status");
  const dataEl = document.getElementById("lotto-gen-data");
  const data = dataEl ? JSON.parse(dataEl.textContent || "{}") : {};
  const recent = Array.isArray(data.recent) && data.recent.length === 45 ? data.recent : null;
  const lastDraw = Array.isArray(data.last) ? data.last : [];
  const STATES = ["", "fix", "out"];
  const LABELS = { "": "선택 안 함", fix: "고정", out: "제외" };
  const MAX_FIXED = 5;
  const state = new Array(46).fill("");
  let lastText = "";

  function track(action) {
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "lotto-number-generator", action: action });
  }

  function randomInt(max) {
    // Uniform integer in [0, max) without modulo bias.
    const buf = new Uint32Array(1);
    const limit = Math.floor(0x100000000 / max) * max;
    do { crypto.getRandomValues(buf); } while (buf[0] >= limit);
    return buf[0] % max;
  }

  function randomUnit() {
    const buf = new Uint32Array(1);
    crypto.getRandomValues(buf);
    return buf[0] / 0x100000000;
  }

  function ballClass(n) {
    if (n <= 10) return "ball-1";
    if (n <= 20) return "ball-2";
    if (n <= 30) return "ball-3";
    if (n <= 40) return "ball-4";
    return "ball-5";
  }

  // ---------- Number board ----------
  const buttons = [];
  for (let n = 1; n <= 45; n++) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "lotto-cell";
    b.dataset.n = String(n);
    b.textContent = n;
    b.addEventListener("click", () => cycle(n));
    board.appendChild(b);
    buttons[n] = b;
  }

  function fixedNumbers() {
    const out = [];
    for (let n = 1; n <= 45; n++) if (state[n] === "fix") out.push(n);
    return out;
  }

  function excludedNumbers() {
    const out = [];
    for (let n = 1; n <= 45; n++) if (state[n] === "out") out.push(n);
    return out;
  }

  function paint(n) {
    const b = buttons[n];
    b.classList.toggle("is-fix", state[n] === "fix");
    b.classList.toggle("is-out", state[n] === "out");
    b.setAttribute("aria-label", n + "번, " + LABELS[state[n]]);
  }

  function updateStatus() {
    boardStatus.textContent = "고정 " + fixedNumbers().length + "개 · 제외 " + excludedNumbers().length + "개";
  }

  function cycle(n) {
    let next = STATES[(STATES.indexOf(state[n]) + 1) % STATES.length];
    if (next === "fix" && fixedNumbers().length >= MAX_FIXED) {
      next = "out";
      error.textContent = "고정수는 " + MAX_FIXED + "개까지 정할 수 있어 " + n + "번은 제외수로 바꿨습니다.";
    } else {
      error.textContent = "";
    }
    state[n] = next;
    paint(n);
    updateStatus();
  }

  document.getElementById("lotto-board-reset").addEventListener("click", () => {
    for (let n = 1; n <= 45; n++) { state[n] = ""; paint(n); }
    updateStatus();
    error.textContent = "";
  });
  for (let n = 1; n <= 45; n++) paint(n);

  // ---------- Drawing ----------
  function weights(mode) {
    const w = new Array(46).fill(1);
    if (!recent || mode === "random") return w;
    const max = Math.max.apply(null, recent);
    for (let n = 1; n <= 45; n++) {
      const c = recent[n - 1];
      w[n] = mode === "hot" ? c + 1 : max - c + 1;
    }
    return w;
  }

  function pickWeighted(pool, w) {
    let total = 0;
    for (const n of pool) total += w[n];
    let r = randomUnit() * total;
    for (let i = 0; i < pool.length; i++) {
      r -= w[pool[i]];
      if (r < 0) return i;
    }
    return pool.length - 1;
  }

  function longestRun(numbers) {
    let best = 1;
    let run = 1;
    for (let i = 1; i < numbers.length; i++) {
      run = numbers[i] === numbers[i - 1] + 1 ? run + 1 : 1;
      if (run > best) best = run;
    }
    return best;
  }

  function oddCount(numbers) {
    return numbers.filter(n => n % 2 === 1).length;
  }

  function acceptable(numbers, opts) {
    if (opts.noRun && longestRun(numbers) >= 3) return false;
    if (opts.noSkew) {
      const odd = oddCount(numbers);
      if (odd === 0 || odd === 6) return false;
    }
    return true;
  }

  function pickGame(include, pool, w, opts) {
    for (let attempt = 0; attempt < 500; attempt++) {
      const picked = include.slice();
      const rest = pool.slice();
      while (picked.length < 6) {
        const i = w ? pickWeighted(rest, w) : randomInt(rest.length);
        picked.push(rest.splice(i, 1)[0]);
      }
      picked.sort((a, b) => a - b);
      if (acceptable(picked, opts)) return picked;
    }
    return null;
  }

  function renderGame(label, numbers) {
    const item = document.createElement("li");
    const tag = document.createElement("span");
    tag.className = "lotto-label";
    tag.textContent = label;
    item.appendChild(tag);
    const group = document.createElement("span");
    group.className = "lotto-balls";
    group.setAttribute("role", "img");
    group.setAttribute("aria-label", label + "게임 " + numbers.join(", "));
    numbers.forEach(n => {
      const ball = document.createElement("span");
      ball.className = "lotto-ball " + ballClass(n);
      ball.textContent = n;
      group.appendChild(ball);
    });
    item.appendChild(group);
    const meta = document.createElement("span");
    meta.className = "lotto-meta";
    const sum = numbers.reduce((a, b) => a + b, 0);
    const odd = oddCount(numbers);
    meta.textContent = "합 " + sum + " · 홀짝 " + odd + ":" + (6 - odd);
    item.appendChild(meta);
    if (data.historyUrl && data.lastRound) {
      const link = document.createElement("a");
      link.className = "lotto-history-link";
      link.href = data.historyUrl + "?my=" + encodeURIComponent(numbers.join(" ")) + "#lr-check";
      link.textContent = "역대 당첨 조회";
      item.appendChild(link);
    }
    return item;
  }

  function draw(byUser) {
    const include = fixedNumbers();
    const exclude = excludedNumbers();
    const noLast = document.getElementById("lotto-no-last");
    const blocked = new Set(exclude);
    if (noLast && noLast.checked) lastDraw.forEach(n => { if (!include.includes(n)) blocked.add(n); });
    const pool = [];
    for (let n = 1; n <= 45; n++) {
      if (!include.includes(n) && !blocked.has(n)) pool.push(n);
    }
    if (pool.length < 6 - include.length) {
      error.textContent = "제외한 번호가 너무 많아 6개를 채울 수 없습니다. 제외수를 줄여 주세요.";
      return;
    }
    const mode = document.getElementById("lotto-mode").value;
    const w = mode === "random" ? null : weights(mode);
    const opts = {
      noRun: document.getElementById("lotto-no-run").checked,
      noSkew: document.getElementById("lotto-no-skew").checked,
    };
    const games = Number(document.getElementById("lotto-games").value);
    const lines = [];
    const items = [];
    for (let g = 0; g < games; g++) {
      const numbers = pickGame(include, pool, w, opts);
      if (!numbers) {
        error.textContent = "고정수와 옵션을 모두 만족하는 조합을 찾지 못했습니다. 옵션을 줄여 보세요.";
        return;
      }
      const label = String.fromCharCode(65 + g);
      items.push(renderGame(label, numbers));
      lines.push(label + ": " + numbers.join(", "));
    }
    error.textContent = "";
    results.replaceChildren.apply(results, items);
    lastText = lines.join("\n");
    if (byUser) track("draw");
  }

  function copy() {
    if (!lastText) return;
    navigator.clipboard.writeText(lastText).then(
      () => { error.textContent = "번호를 복사했습니다."; track("copy"); },
      () => { error.textContent = "복사하지 못했습니다. 번호를 직접 선택해 복사하세요."; }
    );
  }

  // Lottery prize withholding: none up to 2,000,000 won; otherwise income tax 20%
  // up to 300,000,000 won and 30% above it (1,000 won ticket cost deducted),
  // plus local income tax of 10% of the income tax. Same rule as src/lotto.rs.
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

  document.getElementById("lotto-draw").addEventListener("click", () => draw(true));
  document.getElementById("lotto-copy").addEventListener("click", copy);
  document.getElementById("lotto-prize").addEventListener("input", updateTax);
  draw(false);
  updateTax();
})();
