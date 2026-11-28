(function () {
  "use strict";

  const search = document.getElementById("project-search");
  const filters = Array.from(document.querySelectorAll(".project-filter"));
  const cards = Array.from(document.querySelectorAll(".project-card"));
  const empty = document.getElementById("project-empty");
  const visibleCount = document.getElementById("visible-count");
  let activeCategory = "all";

  function filterProjects() {
    const query = search.value.trim().toLocaleLowerCase();
    let visible = 0;

    cards.forEach(card => {
      const categoryMatch = activeCategory === "all" || card.dataset.category === activeCategory;
      const searchText = (card.textContent + " " + (card.dataset.search || "")).toLocaleLowerCase();
      const searchMatch = !query || searchText.includes(query);
      const show = categoryMatch && searchMatch;
      card.hidden = !show;
      if (show) visible++;
    });

    visibleCount.textContent = visible;
    empty.hidden = visible !== 0;
  }

  filters.forEach(filter => {
    filter.addEventListener("click", () => {
      activeCategory = filter.dataset.filter;
      filters.forEach(item => {
        const active = item === filter;
        item.classList.toggle("is-active", active);
        item.setAttribute("aria-pressed", active ? "true" : "false");
      });
      filterProjects();
    });
  });

  search.addEventListener("input", filterProjects);
})();
