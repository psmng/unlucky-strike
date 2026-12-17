(function () {
  "use strict";
  // 시세 추이: one chart per 전용면적, switched by the area buttons.
  var section = document.querySelector(".ac-chart");
  if (!section) return;
  var buttons = section.querySelectorAll("[data-area]");
  var panels = section.querySelectorAll("[data-area-panel]");
  Array.prototype.forEach.call(buttons, function (button) {
    button.addEventListener("click", function () {
      var key = button.getAttribute("data-area");
      Array.prototype.forEach.call(buttons, function (b) {
        b.setAttribute("aria-pressed", b === button ? "true" : "false");
      });
      Array.prototype.forEach.call(panels, function (p) {
        p.hidden = p.getAttribute("data-area-panel") !== key;
      });
      window.dataLayer = window.dataLayer || [];
      window.dataLayer.push({ event: "tool_use", tool: "apt-complex", action: "chart_area" });
    });
  });
})();
