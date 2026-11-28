(function () {
  "use strict";

  const patternInput = document.getElementById("regex-pattern");
  const flagsInput = document.getElementById("regex-flags");
  const textInput = document.getElementById("regex-text");
  const replacementInput = document.getElementById("regex-replacement");
  const highlight = document.getElementById("regex-highlight");
  const replaced = document.getElementById("regex-replaced");
  const notice = document.getElementById("regex-notice");
  const status = document.getElementById("regex-status");

  const MAX_TEXT_LENGTH = 200000;
  const MAX_MATCHES = 1000;
  const WORKER_TIMEOUT_MS = 700;
  let updateTimer = null;
  let activeWorker = null;
  let activeTimer = null;
  let runId = 0;

  const workerSource = `
    self.onmessage = function(event) {
      const payload = event.data;
      const started = performance.now();
      try {
        if (payload.text.length > ${MAX_TEXT_LENGTH}) {
          throw new Error("TEST_STRING_LIMIT");
        }
        let flags = payload.flags || "";
        try { new RegExp("", flags + "d"); } catch (error) { }
        if (!/d/.test(flags)) {
          try { new RegExp("", flags + "d"); flags += "d"; } catch (error) {}
        }
        const regex = new RegExp(payload.pattern, flags);

        const matches = [];
        let match;
        let loops = 0;
        while ((match = regex.exec(payload.text)) !== null) {
          loops++;
          if (matches.length >= ${MAX_MATCHES}) break;
          const captures = Array.from(match).map(function(value, index) {
            const bounds = match.indices && match.indices[index];
            return {
              index: index,
              value: value === undefined ? null : value,
              start: bounds ? bounds[0] : null,
              end: bounds ? bounds[1] : null
            };
          });
          const named = {};
          if (match.groups) {
            Object.keys(match.groups).forEach(function(name) {
              named[name] = match.groups[name];
              if (match.indices && match.indices.groups) {
                const bounds = match.indices.groups[name];
                named[name] = {
                  value: match.groups[name],
                  start: bounds ? bounds[0] : null,
                  end: bounds ? bounds[1] : null
                };
              }
            });
          }
          matches.push({
            value: match[0],
            start: match.index,
            end: match.index + match[0].length,
            captures: captures,
            named: named
          });

          if (match[0] === "") {
            if (typeof regex.lastIndex === "number") regex.lastIndex++;
            else break;
          }
          if (!regex.global) break;
          if (loops > ${MAX_MATCHES * 2}) break;
        }

        let replacement = payload.text;
        try {
          replacement = payload.text.replace(
            new RegExp(payload.pattern, payload.flags || ""),
            payload.replacement
          );
        } catch (error) {
          replacement = "치환에 실패했습니다: " + error.message;
        }

        self.postMessage({
          ok: true,
          matches: matches,
          replacement: replacement,
          elapsed: performance.now() - started
        });
      } catch (error) {
        self.postMessage({
          ok: false,
          error: error && error.message ? error.message : String(error)
        });
      }
    };
  `;

  function escapeHtml(value) {
    const element = document.createElement("div");
    element.textContent = value == null ? "" : String(value);
    return element.innerHTML;
  }

  function sanitizeFlags(flags) {
    const allowed = ["d", "g", "i", "m", "s", "u", "v", "y"];
    const seen = new Set();
    return Array.from(flags).filter(flag => {
      if (!allowed.includes(flag) || seen.has(flag)) return false;
      seen.add(flag);
      return true;
    }).join("");
  }

  function setStatus(message, isError) {
    status.textContent = message;
    status.classList.toggle("is-error", Boolean(isError));
  }

  function getLineColumn(text, index) {
    const before = text.slice(0, index);
    const lines = before.split("\n");
    return {
      line: lines.length,
      column: lines[lines.length - 1].length + 1
    };
  }

  function renderHighlight(text, matches) {
    if (!text) {
      highlight.textContent = "";
      return;
    }
    if (!matches.length) {
      highlight.textContent = text;
      return;
    }

    const fragment = document.createDocumentFragment();
    let cursor = 0;
    matches.forEach(match => {
      if (match.start < cursor) return;
      if (match.start > cursor) {
        fragment.append(document.createTextNode(text.slice(cursor, match.start)));
      }
      const mark = document.createElement("mark");
      mark.className = "regex-match";
      mark.textContent = text.slice(match.start, match.end) || "(zero-width)";
      fragment.append(mark);
      cursor = Math.max(cursor, match.end);
    });
    if (cursor < text.length) {
      fragment.append(document.createTextNode(text.slice(cursor)));
    }
    highlight.replaceChildren(fragment);
  }

  function renderMatchDetail(text, matches) {
    const detail = document.getElementById("regex-match-detail");
    if (!matches.length) {
      detail.innerHTML = "<p>매칭 결과가 없습니다.</p>";
      return;
    }

    detail.innerHTML = matches.map((match, index) => {
      const location = getLineColumn(text, match.start);
      const captureRows = match.captures
        .slice(1)
        .map(capture => {
          const label = capture.index === 0 ? "0" : String(capture.index);
          const value = capture.value === null ? "undefined" : String(capture.value);
          return "<div><dt>$" + label + "</dt><dd>" + escapeHtml(value) + "</dd></div>";
        })
        .join("");

      const namedEntries = Object.entries(match.named);
      const namedRows = namedEntries.map(([name, capture]) => {
        const value = capture && typeof capture === "object" ? capture.value : capture;
        return "<div><dt>&lt;" + escapeHtml(name) + "&gt;</dt><dd>" +
          escapeHtml(value === undefined ? "undefined" : String(value)) + "</dd></div>";
      }).join("");

      return '<article class="regex-match-card">' +
        '<div class="regex-match-card-header"><span>Match ' + (index + 1) +
        '</span><span>' + location.line + ':' + location.column + '</span></div>' +
        '<div class="regex-match-card-value">' + escapeHtml(match.value || "(empty)") + '</div>' +
        (captureRows || namedRows ? "<dl>" + captureRows + namedRows + "</dl>" : "") +
        "</article>";
    }).join("");
  }

  function runTest() {
    if (activeWorker) activeWorker.terminate();
    clearTimeout(activeTimer);

    const pattern = patternInput.value;
    const text = textInput.value;
    const flags = sanitizeFlags(flagsInput.value);
    const replacement = replacementInput.value;
    const currentRun = ++runId;

    if (flagsInput.value !== flags) flagsInput.value = flags;
    document.getElementById("regex-summary-length").textContent =
      text.length.toLocaleString("ko-KR") + " chars";

    if (!pattern) {
      setStatus("READY");
      highlight.textContent = text;
      replaced.textContent = text;
      document.getElementById("regex-match-count").textContent = "0 matches";
      document.getElementById("regex-summary-matches").textContent = "0";
      document.getElementById("regex-summary-groups").textContent = "0";
      document.getElementById("regex-summary-time").textContent = "0 ms";
      document.getElementById("regex-match-detail").innerHTML = "<p>패턴을 입력하세요.</p>";
      notice.textContent = "";
      return;
    }

    if (text.length > MAX_TEXT_LENGTH) {
      setStatus("TEXT TOO LARGE", true);
      notice.textContent = "성능 보호를 위해 테스트 문자열은 " +
        MAX_TEXT_LENGTH.toLocaleString("ko-KR") + "자까지 지원합니다.";
      return;
    }

    setStatus("RUNNING");
    notice.textContent = "";

    const blob = new Blob([workerSource], { type: "text/javascript" });
    const workerUrl = URL.createObjectURL(blob);
    const worker = new Worker(workerUrl);
    activeWorker = worker;

    activeTimer = setTimeout(() => {
      if (runId !== currentRun) return;
      worker.terminate();
      activeWorker = null;
      setStatus("TIMEOUT", true);
      notice.textContent =
        "실행 시간 제한(" + WORKER_TIMEOUT_MS + "ms)을 초과했습니다. 패턴을 단순화하거나 입력 범위를 줄이세요.";
      URL.revokeObjectURL(workerUrl);
    }, WORKER_TIMEOUT_MS);

    worker.onmessage = event => {
      clearTimeout(activeTimer);
      URL.revokeObjectURL(workerUrl);
      if (runId !== currentRun) return;
      worker.terminate();
      activeWorker = null;
      const payload = event.data;

      if (!payload.ok) {
        setStatus("INVALID", true);
        highlight.textContent = text;
        replaced.textContent = text;
        document.getElementById("regex-match-count").textContent = "0 matches";
        document.getElementById("regex-summary-matches").textContent = "0";
        document.getElementById("regex-summary-groups").textContent = "0";
        document.getElementById("regex-summary-time").textContent = "0 ms";
        document.getElementById("regex-match-detail").innerHTML =
          "<p>" + escapeHtml(payload.error) + "</p>";
        notice.textContent =
          payload.error === "TEST_STRING_LIMIT"
            ? "테스트 문자열이 너무 깁니다."
            : "정규식 문법을 확인하세요.";
        return;
      }

      setStatus(payload.matches.length >= MAX_MATCHES ? "LIMITED" : "VALID");
      renderHighlight(text, payload.matches);
      replaced.textContent = payload.replacement;
      renderMatchDetail(text, payload.matches);

      const matchCount = payload.matches.length;
      const groupCount = payload.matches.reduce((count, match) =>
        count + Math.max(match.captures.length - 1, Object.keys(match.named).length), 0);
      document.getElementById("regex-match-count").textContent =
        matchCount.toLocaleString("ko-KR") + " matches";
      document.getElementById("regex-summary-matches").textContent =
        matchCount.toLocaleString("ko-KR");
      document.getElementById("regex-summary-groups").textContent =
        groupCount.toLocaleString("ko-KR");
      document.getElementById("regex-summary-time").textContent =
        payload.elapsed.toFixed(2) + " ms";

      if (matchCount >= MAX_MATCHES) {
        notice.textContent =
          "매칭 결과가 " + MAX_MATCHES.toLocaleString("ko-KR") + "개로 제한되었습니다.";
      }
    };

    worker.onerror = event => {
      clearTimeout(activeTimer);
      URL.revokeObjectURL(workerUrl);
      worker.terminate();
      activeWorker = null;
      setStatus("ERROR", true);
      notice.textContent = "워커 실행 중 오류가 발생했습니다." +
        (event.message ? " " + event.message : "");
    };

    worker.postMessage({
      pattern,
      flags,
      text,
      replacement
    });
  }

  function scheduleRun() {
    clearTimeout(updateTimer);
    updateTimer = setTimeout(runTest, 80);
  }

  [patternInput, flagsInput, textInput, replacementInput].forEach(control => {
    control.addEventListener("input", scheduleRun);
  });

  document.querySelectorAll(".regex-options button").forEach(button => {
    button.addEventListener("click", () => {
      patternInput.value = button.dataset.pattern;
      flagsInput.value = button.dataset.flags;
      scheduleRun();
    });
  });

  document.getElementById("regex-load-example").addEventListener("click", () => {
    textInput.value =
      "Kim kim@example.com\nLee lee.test@example.co.kr\n" +
      "지원 문의: help@unluckystrike.com\n2026-11-28";
    scheduleRun();
  });

  document.getElementById("regex-copy-replacement").addEventListener("click", async () => {
    const value = replaced.textContent;
    if (!value) {
      notice.textContent = "복사할 치환 결과가 없습니다.";
      return;
    }
    try {
      await navigator.clipboard.writeText(value);
      notice.textContent = "치환 결과를 클립보드에 복사했습니다.";
    } catch (error) {
      notice.textContent = "클립보드 복사 권한이 필요합니다.";
    }
  });

  runTest();
})();
