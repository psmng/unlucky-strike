(function () {
  "use strict";
  // Charts and yearly tables: one panel per 전용면적, switched by the area
  // buttons. The two sections (시세 추이, 연도별 시세) follow each other when
  // both have the chosen area.
  var sections = document.querySelectorAll(".ac-chart");
  var buttons = document.querySelectorAll(".ac-chart [data-area]");

  function show(section, key) {
    if (!section.querySelector('[data-area-panel="' + key + '"]')) return;
    Array.prototype.forEach.call(section.querySelectorAll("[data-area]"), function (b) {
      b.setAttribute("aria-pressed", b.getAttribute("data-area") === key ? "true" : "false");
    });
    Array.prototype.forEach.call(section.querySelectorAll("[data-area-panel]"), function (p) {
      p.hidden = p.getAttribute("data-area-panel") !== key;
    });
  }

  Array.prototype.forEach.call(buttons, function (button) {
    button.addEventListener("click", function () {
      var key = button.getAttribute("data-area");
      Array.prototype.forEach.call(sections, function (section) { show(section, key); });
      window.dataLayer = window.dataLayer || [];
      window.dataLayer.push({ event: "tool_use", tool: "apt-complex", action: "chart_area" });
    });
  });
})();
