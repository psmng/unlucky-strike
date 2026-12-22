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

  // Lists with checkboxes: tick the whole page, count what is ticked.
  var bulk = document.querySelector("[data-bulk]");
  if (bulk) {
    var all = bulk.querySelector("[data-bulk-all]");
    var allBox = all.querySelector("input");
    var count = bulk.querySelector("[data-bulk-count]");
    var submit = bulk.querySelector("button[type=submit]");
    var boxes = Array.prototype.slice.call(bulk.querySelectorAll("input[name=id]"));
    var refresh = function () {
      var n = boxes.filter(function (b) { return b.checked; }).length;
      count.textContent = n ? " (" + n + ")" : "";
      submit.disabled = !n;
      allBox.checked = n === boxes.length;
      allBox.indeterminate = n > 0 && n < boxes.length;
    };
    all.hidden = false;
    allBox.addEventListener("change", function () {
      boxes.forEach(function (b) { b.checked = allBox.checked; });
      refresh();
    });
    bulk.addEventListener("change", refresh);
    // Back from the confirm page the browser may restore the ticks late.
    window.addEventListener("pageshow", refresh);
    refresh();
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
