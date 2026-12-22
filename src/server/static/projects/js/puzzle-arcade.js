(function () {
  "use strict";
  const { read, formatTime } = window.ArcadeGame;
  const number = key => Number(read(key, 0)) || 0;

  const records = {
    "2048": () => number("arcade-2048-best") && "최고 " + number("arcade-2048-best").toLocaleString("ko-KR") + "점",
    mines: () => {
      const stats = read("arcade-mines-stats", {}) || {};
      return [["easy", "초급"], ["normal", "중급"], ["hard", "고급"]]
        .filter(([level]) => stats[level] && stats[level].best)
        .map(([level, name]) => name + " " + formatTime(stats[level].best)).join(", ");
    },
    memory: () => [["-easy", "쉬움"], ["", "보통"], ["-hard", "어려움"]]
      .filter(([suffix]) => number("arcade-memory-best" + suffix))
      .map(([suffix, name]) => name + " " + number("arcade-memory-best" + suffix) + "번").join(", "),
    solitaire: () => [["", "1장"], ["-3", "3장"]]
      .filter(([suffix]) => number("arcade-solitaire-best" + suffix))
      .map(([suffix, name]) => name + " " + number("arcade-solitaire-best" + suffix) + "번 이동").join(", ")
  };

  // Show new records after coming back with the browser's back button too.
  function show() {
    document.querySelectorAll("[data-game]").forEach(card => {
      const game = card.dataset.game;
      card.querySelector(".arcade-record").textContent = records[game]() || "아직 없음";
      card.querySelector(".arcade-play-link").textContent = read("arcade-" + game + "-game", null) ? "이어하기" : "게임하기";
    });
  }
  window.addEventListener("pageshow", show);
  show();
})();
