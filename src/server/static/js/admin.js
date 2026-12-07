// Every /admin/ page: the phone menu button and the "/" search shortcut.
(function () {
  "use strict";

  var toggle = document.querySelector(".adm-menu-toggle");
  var side = document.getElementById("adm-side");
  if (toggle && side) {
    document.documentElement.classList.add("adm-js");
    toggle.addEventListener("click", function () {
      var open = side.classList.toggle("is-open");
      toggle.setAttribute("aria-expanded", open ? "true" : "false");
    });
  }

  // "/" focuses the list search box, as on GitHub and Gmail.
  var search = document.querySelector("[data-hotkey='/']");
  if (search) {
    document.addEventListener("keydown", function (e) {
      if (e.key !== "/" || e.ctrlKey || e.metaKey || e.altKey) { return; }
      var t = e.target;
      if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) { return; }
      e.preventDefault();
      search.focus();
      search.select();
    });
  }
})();
