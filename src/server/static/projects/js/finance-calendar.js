(function () {
  "use strict";

  const filter = document.getElementById("fc-filter");
  const table = document.getElementById("fc-table");
  const status = document.getElementById("fc-status");
  if (!filter || !table) return;

  const buttons = Array.from(filter.querySelectorAll("button"));
  let tracked = false;

  function show(kind) {
    let count = 0;
    Array.from(table.tBodies).forEach(function (body) {
      let visible = 0;
      body.querySelectorAll("tr[data-kind]").forEach(function (row) {
        row.hidden = kind !== "" && row.dataset.kind !== kind;
        if (!row.hidden) visible += 1;
      });
      body.hidden = visible === 0; // A month without this kind of event.
      count += visible;
    });
    buttons.forEach(function (b) {
      b.setAttribute("aria-pressed", String(b.dataset.kind === kind));
    });
    return count;
  }

  filter.hidden = false; // The buttons only work with JavaScript.
  filter.addEventListener("click", function (event) {
    const button = event.target.closest("button");
    if (!button) return;
    status.textContent = "일정 " + show(button.dataset.kind) + "건을 표시합니다.";
    if (!tracked && window.dataLayer) {
      tracked = true;
      window.dataLayer.push({ event: "tool_use", tool: "finance-calendar", action: "filter" });
    }
  });
})();
