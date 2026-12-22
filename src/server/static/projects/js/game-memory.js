(function () {
  "use strict";
  const game = window.ArcadeGame;
  const $ = id => document.getElementById(id);
  const board = $("board-memory");
  const LEVEL_KEY = "arcade-memory-level";
  // The 8-pair board keeps the key it had when it was the only one.
  const LEVELS = {
    easy: { name: "쉬움", pairs: 6, key: "arcade-memory-best-easy" },
    normal: { name: "보통", pairs: 8, key: "arcade-memory-best" },
    hard: { name: "어려움", pairs: 15, key: "arcade-memory-best-hard" }
  };
  const SHOW_MS = 900;
  // Drawn on a 24x24 grid. Text symbols would turn into emoji on phones.
  const ICONS = [
    { name: "별", color: "#b7791f", path: "M12 2l3 6.6 7.2.8-5.4 4.8 1.6 7.1L12 17.6l-6.4 3.7 1.6-7.1L1.8 9.4 9 8.6z" },
    { name: "동그라미", color: "#1a5fb4", path: "M12 2.5a9.5 9.5 0 1 0 0 19 9.5 9.5 0 0 0 0-19z" },
    { name: "세모", color: "#2f7d32", path: "M12 2.5L22.5 21h-21z" },
    { name: "마름모", color: "#6a3d9a", path: "M12 1.5L21 12l-9 10.5L3 12z" },
    { name: "하트", color: "#c4161c", path: "M12 21.5C4 15.5 1.5 11.8 1.5 8.2A5.6 5.6 0 0 1 12 5.6a5.6 5.6 0 0 1 10.5 2.6c0 3.6-2.5 7.3-10.5 13.3z" },
    { name: "달", color: "#4a5568", path: "M15.5 2A10.2 10.2 0 1 0 22 16.2 8.6 8.6 0 0 1 15.5 2z" },
    { name: "십자", color: "#00796b", path: "M8.5 2h7v6.5H22v7h-6.5V22h-7v-6.5H2v-7h6.5z" },
    { name: "번개", color: "#d9480f", path: "M14 1.5L4 13.5h6.5L8.5 22.5 20 9.5h-7z" },
    { name: "물방울", color: "#0b7fab", path: "M12 1.5c4.5 6 7.5 9.5 7.5 13.2a7.5 7.5 0 0 1-15 0C4.5 11 7.5 7.5 12 1.5z" },
    { name: "집", color: "#8b4513", path: "M12 2L1.5 11.5h3V21.5h5.5v-6h4v6h5.5v-10h3z" },
    { name: "화살표", color: "#1d1d1d", path: "M13 3l9.5 9-9.5 9v-5.5H1.5v-7H13z" },
    { name: "음표", color: "#ad1457", path: "M9 3.5l12-2v14.8a3.6 3.2 0 1 1-3-3.1V7l-6 1v10.8a3.6 3.2 0 1 1-3-3.1z" },
    { name: "꽃", color: "#c2558a", path: "M12 9a4.2 4.2 0 1 0-3 3 4.2 4.2 0 1 0 3 3 4.2 4.2 0 1 0 3-3 4.2 4.2 0 1 0-3-3z" },
    { name: "모래시계", color: "#7a5c00", path: "M4 1.5h16v3.5l-6 7 6 7v3.5H4V19l6-7-6-7z" },
    { name: "깃발", color: "#a4161a", path: "M4 1.5h2.5V3H21l-4 5 4 5H6.5v9.5H4z" }
  ];

  let level = game.read(LEVEL_KEY, "normal");
  if (!LEVELS[level]) level = "normal";
  let cards = [];    // {icon, open, matched, button}
  let open = [], moves = 0, played = false, closeTimer = null;
  const clock = game.clock($("memory-time"));
  const best = () => Number(game.read(LEVELS[level].key, 0)) || 0;

  function columns() { return getComputedStyle(board).gridTemplateColumns.split(" ").length; }

  function iconElement(icon) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("d", icon.path);
    path.setAttribute("fill", icon.color);
    svg.appendChild(path);
    return svg;
  }
  // The picture is only in the page while the card is open.
  function paint(index) {
    const card = cards[index], button = card.button, shown = card.open || card.matched;
    button.className = "memory-card" + (shown ? " is-open" : "") + (card.matched ? " is-matched" : "");
    button.textContent = "";
    if (shown) button.appendChild(iconElement(card.icon));
    button.setAttribute("aria-label", (index + 1) + "번 카드, " +
      (shown ? card.icon.name : "뒤집힌 카드") + (card.matched ? ", 짝을 찾음" : ""));
  }

  function restart() {
    clearTimeout(closeTimer);
    closeTimer = null;
    clock.stop(); clock.set(0);
    open = []; moves = 0; played = false;
    const icons = game.shuffle(ICONS.slice()).slice(0, LEVELS[level].pairs);
    board.textContent = "";
    board.dataset.level = level;
    cards = game.shuffle([...icons, ...icons]).map((icon, index) => {
      const button = document.createElement("button");
      button.type = "button";
      button.tabIndex = index ? -1 : 0;
      button.addEventListener("click", () => flip(index));
      board.appendChild(button);
      return { icon: icon, open: false, matched: false, button: button };
    });
    cards.forEach((_, index) => paint(index));
    $("memory-moves").textContent = "0";
    $("memory-best").textContent = best() || "-";
    game.result("");
  }

  function closeOpen() {
    clearTimeout(closeTimer);
    closeTimer = null;
    const list = open;
    open = [];
    list.forEach(index => { cards[index].open = false; paint(index); });
  }

  function flip(index) {
    const card = cards[index];
    if (card.matched) return;
    // Two different cards are still showing: turn them back now instead of making the player wait.
    if (open.length === 2) closeOpen();
    if (card.open) return;
    if (!played) { played = true; clock.start(); game.track("game-memory", "play"); }
    card.open = true;
    open.push(index);
    paint(index);
    if (open.length < 2) { game.announce(card.icon.name); return; }

    moves++;
    $("memory-moves").textContent = moves;
    const [a, b] = open;
    if (cards[a].icon !== cards[b].icon) {
      game.announce(card.icon.name + ", 짝이 아닙니다.");
      closeTimer = setTimeout(closeOpen, SHOW_MS);
      return;
    }
    open = [];
    [a, b].forEach(i => { cards[i].matched = true; paint(i); });
    const left = cards.filter(item => !item.matched).length / 2;
    if (left) { game.announce(card.icon.name + " 짝을 찾았습니다. 남은 짝 " + left + "개"); return; }

    clock.stop();
    const record = !best() || moves < best();
    if (record) game.write(LEVELS[level].key, moves);
    $("memory-best").textContent = best() || moves;
    const summary = moves + "번 이동, " + game.speakTime(clock.seconds);
    game.result("모두 완성했습니다! " + summary + (record ? ", 최고 기록입니다." : ""),
      { share: { tool: "game-memory", text: "카드 짝맞추기 " + LEVELS[level].name + " " + summary } });
  }

  $("restart-memory").addEventListener("click", restart);
  game.gridKeys(board, columns);
  game.choice($("memory-levels"), level, value => {
    level = value;
    game.write(LEVEL_KEY, level);
    restart();
  });
  restart();
})();
