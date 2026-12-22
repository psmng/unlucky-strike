// Boxes that scroll sideways (wide tables on phones) can only be read with a
// keyboard if they take focus. Only boxes that really overflow become a Tab
// stop, and they stop being one when the window gets wide enough.
(function () {
  "use strict";

  if (!window.ResizeObserver) return;
  // Blog posts: a bare <table> scrolls by itself on phones (style.css).
  const boxes = document.querySelectorAll(".table-scroll, .mk-scroll, .be-scroll, .jx-scroll, .site-main table:not(.data-table), .site-main pre");

  function textOf(element) {
    const copy = element.cloneNode(true);
    // Side notes in headings: "금리 <small>연 %</small>".
    copy.querySelectorAll("small, .more").forEach(note => note.remove());
    return copy.textContent.trim().replace(/\s+/g, " ");
  }

  // The table's caption, else the nearest heading before the box.
  function nameOf(box) {
    const caption = box.querySelector("caption");
    if (caption && textOf(caption)) return textOf(caption);
    for (let node = box; node && !node.matches("main, body"); node = node.parentElement) {
      for (let prev = node.previousElementSibling; prev; prev = prev.previousElementSibling) {
        if (/^H[1-4]$/.test(prev.tagName)) return textOf(prev);
      }
    }
    return "";
  }

  function check(box) {
    const scrolls = box.scrollWidth > box.clientWidth + 1 && getComputedStyle(box).overflowX !== "visible";
    if (scrolls === box.hasAttribute("data-scroll-focus")) return;
    if (scrolls) {
      box.setAttribute("data-scroll-focus", "");
      box.tabIndex = 0;
      // A <table> or <pre> keeps its own meaning; a plain box needs a role to be named.
      if (box.tagName === "DIV") {
        const name = nameOf(box);
        box.setAttribute("role", "group");
        box.setAttribute("aria-label", (name ? name + ", " : "") + "좌우로 스크롤되는 표");
      }
    } else {
      ["data-scroll-focus", "tabindex", "role", "aria-label"].forEach(name => box.removeAttribute(name));
    }
  }

  const observer = new ResizeObserver(entries => {
    new Set(entries.map(entry => entry.target.closest("[data-scroll-box]"))).forEach(box => box && check(box));
  });
  boxes.forEach(box => {
    if (box.hasAttribute("tabindex")) return;
    box.setAttribute("data-scroll-box", "");
    observer.observe(box);
    // Page scripts fill tables later: that resizes the table, not always the box.
    if (box.firstElementChild) observer.observe(box.firstElementChild);
  });
})();
