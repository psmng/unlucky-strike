(function () {
  "use strict";
  // Count package downloads (file kind only).
  document.querySelectorAll("[data-download]").forEach(function (link) {
    link.addEventListener("click", function () {
      window.dataLayer = window.dataLayer || [];
      window.dataLayer.push({ event: "tool_use", tool: "incoming", action: "download" });
    });
  });
})();
