// Reads out large 원 amounts under a number field: 350000000 -> "3억 5,000만 원".
// Fields opt in with the won_hint("<input id>") macro (templates/_won_hint.html).
(function (root) {
  "use strict";

  const UNITS = [[1e12, "조"], [1e8, "억"], [1e4, "만"]];
  const LIMIT = 1e16;

  // Empty under 1만 (short enough to read as typed) and for anything that is not an amount.
  function wonText(value) {
    let rest = Math.round(Number(value));
    if (!Number.isFinite(rest) || rest < 1e4 || rest >= LIMIT) return "";
    const parts = [];
    UNITS.forEach(([size, name]) => {
      const count = Math.floor(rest / size);
      if (count) parts.push(count.toLocaleString("ko-KR") + name);
      rest -= count * size;
    });
    if (rest) parts.push(rest.toLocaleString("ko-KR") + "원");
    return parts.join(" ") + (rest ? "" : " 원");
  }

  root.wonText = wonText;
  if (!root.document) return;

  const hints = [...document.querySelectorAll("[data-won-for]")]
    .map(hint => ({ hint, input: document.getElementById(hint.dataset.wonFor) }))
    .filter(pair => pair.input);

  function update() {
    hints.forEach(({ hint, input }) => {
      const text = wonText(input.value);
      if (hint.textContent !== text) hint.textContent = text;
    });
  }

  // The hint is aria-hidden so it stays out of the field's label; screen
  // readers get it as the field's description instead.
  hints.forEach(({ hint, input }) => {
    input.setAttribute("aria-describedby", [input.getAttribute("aria-describedby"), hint.id].filter(Boolean).join(" "));
  });
  // On document, so page scripts that set another amount (e.g. a new default
  // when a select changes) have already run.
  document.addEventListener("input", update);
  document.addEventListener("change", update);
  // Values the browser restores on back or reload.
  window.addEventListener("pageshow", update);
  update();
})(typeof window !== "undefined" ? window : globalThis);
