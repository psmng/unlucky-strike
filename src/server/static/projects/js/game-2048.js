(function () {
  "use strict";
  const game = window.ArcadeGame;
  const $ = id => document.getElementById(id);
  const board = $("board-2048");
  const layer = $("tiles-2048");
  const undoButton = $("undo-2048");
  const BEST_KEY = "arcade-2048-best", TILE_KEY = "arcade-2048-tile", SAVE_KEY = "arcade-2048-game";
  const SLIDE_MS = 110, HISTORY = 20;
  const NAMES = { left: "왼쪽", right: "오른쪽", up: "위", down: "아래" };

  let grid = [];       // 16 slots, each null or {value, element}
  let score = 0, won = false, over = false, played = false;
  let history = [];    // {values, score}
  let settle = null;   // finishes the running slide animation
  let best = Number(game.read(BEST_KEY, 0)) || 0;
  let bestTile = Number(game.read(TILE_KEY, 0)) || 0;

  const values = () => grid.map(tile => tile ? tile.value : 0);

  function place(element, index) {
    element.style.setProperty("--x", index % 4);
    element.style.setProperty("--y", Math.floor(index / 4));
  }
  function paint(element, value) {
    element.dataset.value = value > 2048 ? "max" : value;
    element.dataset.digits = String(value).length;
    element.textContent = value;
  }
  function makeTile(value, index, effect) {
    const element = document.createElement("div");
    element.className = "tile-2048" + (effect ? " " + effect : "");
    paint(element, value);
    place(element, index);
    layer.appendChild(element);
    grid[index] = { value: value, element: element };
  }
  function addTile() {
    const empty = grid.map((tile, index) => tile ? -1 : index).filter(index => index >= 0);
    if (!empty.length) return;
    makeTile(Math.random() < 0.9 ? 2 : 4, empty[Math.floor(Math.random() * empty.length)], "is-new");
  }
  function load(list) {
    if (settle) settle();
    layer.textContent = "";
    grid = Array(16).fill(null);
    list.forEach((value, index) => { if (value) makeTile(value, index); });
  }

  function canMove() {
    const list = values();
    if (list.includes(0)) return true;
    return list.some((value, i) => (i % 4 < 3 && value === list[i + 1]) || (i < 12 && value === list[i + 4]));
  }

  function refresh() {
    const list = values();
    const top = Math.max(...list);
    if (score > best) { best = score; game.write(BEST_KEY, best); }
    if (top > bestTile) { bestTile = top; game.write(TILE_KEY, bestTile); }
    $("score-2048").textContent = score.toLocaleString("ko-KR");
    $("best-2048").textContent = best.toLocaleString("ko-KR");
    $("tile-2048-best").textContent = bestTile ? bestTile.toLocaleString("ko-KR") : "-";
    undoButton.disabled = !history.length;
    board.classList.toggle("is-over", over);
    $("state-2048").textContent = [0, 1, 2, 3].map(row =>
      (row + 1) + "행: " + list.slice(row * 4, row * 4 + 4).map(value => value || "빈칸").join(", ")).join(". ");
    if (over || !played) game.remove(SAVE_KEY);
    else game.write(SAVE_KEY, { values: list, score: score, won: won, history: history });
  }

  function showResult() {
    const top = Math.max(...values());
    if (over) {
      game.result("게임 종료! 점수 " + score.toLocaleString("ko-KR") + ", 가장 큰 타일 " + top,
        { share: { tool: "game-2048", text: "2048 " + score.toLocaleString("ko-KR") + "점, 가장 큰 타일 " + top } });
    } else if (won) {
      game.result("2048 달성! 계속해서 더 큰 타일에 도전할 수 있습니다.",
        { share: { tool: "game-2048", text: "2048 타일 완성, " + score.toLocaleString("ko-KR") + "점" } });
    } else game.result("");
  }

  function lineIndexes(direction, i) {
    const line = [0, 1, 2, 3].map(j => direction === "left" || direction === "right" ? i * 4 + j : j * 4 + i);
    return direction === "right" || direction === "down" ? line.reverse() : line;
  }

  function move(direction) {
    if (over) return;
    if (settle) settle();
    const before = values();
    const beforeScore = score;
    const next = Array(16).fill(null);
    const merges = [];
    for (let i = 0; i < 4; i++) {
      const line = lineIndexes(direction, i);
      const tiles = line.map(index => grid[index]).filter(Boolean);
      let slot = 0;
      for (let k = 0; k < tiles.length; k++, slot++) {
        const tile = tiles[k], target = line[slot];
        next[target] = tile;
        place(tile.element, target);
        if (tiles[k + 1] && tiles[k + 1].value === tile.value) {
          const other = tiles[++k];
          place(other.element, target);
          tile.value *= 2;
          score += tile.value;
          merges.push({ tile: tile, other: other });
        }
      }
    }
    grid = next;
    if (before.join() === values().join()) return;

    if (!played) { played = true; game.track("game-2048", "play"); }
    history.push({ values: before, score: beforeScore });
    if (history.length > HISTORY) history.shift();

    // Merged tiles change their number once both halves have arrived.
    const finish = () => {
      clearTimeout(timer);
      settle = null;
      merges.forEach(({ tile, other }) => {
        other.element.remove();
        paint(tile.element, tile.value);
        tile.element.classList.remove("is-new", "is-merged");
        void tile.element.offsetWidth; // restarts the pop animation
        tile.element.classList.add("is-merged");
      });
    };
    const timer = setTimeout(finish, SLIDE_MS);
    settle = finish;
    if (game.reducedMotion) finish();

    addTile();
    const reached = !won && values().includes(2048);
    if (reached) won = true;
    over = !canMove();
    refresh();
    if (reached || over) showResult();
    game.announce(NAMES[direction] + (merges.length ? ", " + merges.map(item => item.tile.value).join(", ") + " 완성" : "") + ", 점수 " + score);
  }

  function undo() {
    const last = history.pop();
    if (!last) return;
    load(last.values);
    score = last.score;
    over = false;
    won = last.values.some(value => value >= 2048);
    refresh();
    showResult();
    game.announce("한 수 되돌렸습니다. 점수 " + score);
    if (undoButton.disabled) board.focus({ preventScroll: true });
  }

  function restart() {
    load([]);
    score = 0; won = false; over = false; played = false; history = [];
    addTile(); addTile();
    refresh();
    showResult();
  }

  function restore() {
    const saved = game.read(SAVE_KEY, null);
    if (!saved || !Array.isArray(saved.values) || saved.values.length !== 16 || !saved.values.some(Boolean)) return false;
    load(saved.values);
    score = Number(saved.score) || 0;
    won = Boolean(saved.won);
    history = Array.isArray(saved.history) ? saved.history : [];
    played = true;
    refresh();
    return true;
  }

  $("restart-2048").addEventListener("click", restart);
  undoButton.addEventListener("click", undo);

  // Arrow keys play only while the board is on screen, so the guide below still scrolls.
  function boardInView() {
    const rect = board.getBoundingClientRect();
    const middle = (rect.top + rect.bottom) / 2;
    return middle > 0 && middle < window.innerHeight;
  }
  document.addEventListener("keydown", event => {
    if (game.isTyping(event.target) || event.altKey || event.shiftKey) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") {
      if (history.length && boardInView()) { event.preventDefault(); undo(); }
      return;
    }
    if (event.ctrlKey || event.metaKey || over || !boardInView()) return;
    const direction = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" }[event.key];
    if (direction) { event.preventDefault(); move(direction); }
  });

  // A swipe counts as soon as it is long enough, without waiting for the finger to lift.
  let start = null;
  board.addEventListener("pointerdown", event => {
    if (event.isPrimary && event.button === 0) start = { x: event.clientX, y: event.clientY };
  });
  window.addEventListener("pointermove", event => {
    if (!start || !event.isPrimary) return;
    const dx = event.clientX - start.x, dy = event.clientY - start.y;
    if (Math.max(Math.abs(dx), Math.abs(dy)) < 24) return;
    start = null;
    move(Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "right" : "left") : (dy > 0 ? "down" : "up"));
  });
  ["pointerup", "pointercancel"].forEach(type => window.addEventListener(type, () => { start = null; }));

  if (!restore()) restart();
})();
