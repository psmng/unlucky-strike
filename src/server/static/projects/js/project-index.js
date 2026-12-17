(function () {
  "use strict";

  // Filters the /projects/ list by name, summary and catalog keywords.
  const search = document.getElementById("project-search");
  const count = document.getElementById("project-count");
  const empty = document.getElementById("project-empty");
  const groups = Array.from(document.querySelectorAll(".pj-group"));

  function filter() {
    const query = search.value.trim().toLocaleLowerCase();
    let visible = 0;
    groups.forEach(group => {
      let shown = 0;
      group.querySelectorAll("li").forEach(item => {
        const text = (item.textContent + " " + (item.dataset.search || "")).toLocaleLowerCase();
        const show = !query || text.includes(query);
        item.hidden = !show;
        if (show) shown++;
      });
      group.hidden = shown === 0;
      visible += shown;
    });
    count.textContent = query ? visible + "개" : "";
    empty.hidden = visible !== 0;
  }

  search.addEventListener("input", filter);
})();
