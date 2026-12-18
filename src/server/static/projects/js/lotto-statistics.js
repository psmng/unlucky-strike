(function () {
  "use strict";

  // Sort the per-number table by a column; a second click reverses it.
  const table = document.getElementById("lotto-stat-table");
  if (!table) return;
  const body = table.tBodies[0];
  let current = "n";
  let ascending = true;

  table.querySelectorAll("button[data-sort]").forEach(button => {
    button.addEventListener("click", () => {
      const key = button.dataset.sort;
      ascending = key === current ? !ascending : key === "n";
      current = key;
      const rows = Array.from(body.rows);
      rows.sort((a, b) => {
        const d = Number(a.dataset[key]) - Number(b.dataset[key]);
        return (ascending ? d : -d) || Number(a.dataset.n) - Number(b.dataset.n);
      });
      body.append(...rows);
      table.querySelectorAll("th[aria-sort]").forEach(th => th.removeAttribute("aria-sort"));
      button.parentElement.setAttribute("aria-sort", ascending ? "ascending" : "descending");
    });
  });
})();
