(function () {
  "use strict";
  const board = document.getElementById("board-2048");
  const result = document.getElementById("game-result");
  let tiles = Array(16).fill(0);
  let score = 0;
  let won = false;
  let best = Number(localStorage.getItem("arcade-2048-best") || 0);
  document.getElementById("best-2048").textContent = best;

  function addTile() {
    const empty = tiles.map((value, index) => value ? -1 : index).filter(index => index >= 0);
    if (!empty.length) return;
    tiles[empty[Math.floor(Math.random() * empty.length)]] = Math.random() < 0.9 ? 2 : 4;
  }
  function render() {
    board.innerHTML = "";
    tiles.forEach(value => {
      const tile = document.createElement("div");
      tile.className = "tile-2048";
      tile.dataset.value = value || "";
      tile.textContent = value || "";
      board.appendChild(tile);
    });
    document.getElementById("score-2048").textContent = score;
  }
  function merge(line) {
    const compact = line.filter(Boolean);
    const out = [];
    for (let i = 0; i < compact.length; i++) {
      if (compact[i] === compact[i + 1]) {
        const value = compact[i] * 2;
        out.push(value);
        score += value;
        i++;
      } else out.push(compact[i]);
    }
    while (out.length < 4) out.push(0);
    return out;
  }
  function canMove() {
    if (tiles.includes(0)) return true;
    for (let i = 0; i < 16; i++) {
      if (i % 4 < 3 && tiles[i] === tiles[i + 1]) return true;
      if (i < 12 && tiles[i] === tiles[i + 4]) return true;
    }
    return false;
  }
  function move(direction) {
    const before = tiles.join(",");
    const next = Array(16).fill(0);
    for (let i = 0; i < 4; i++) {
      const line = [];
      for (let j = 0; j < 4; j++) {
        const index = direction === "left" ? i * 4 + j
          : direction === "right" ? i * 4 + (3 - j)
          : direction === "up" ? j * 4 + i
          : (3 - j) * 4 + i;
        line.push(tiles[index]);
      }
      const merged = merge(line);
      for (let j = 0; j < 4; j++) {
        const index = direction === "left" ? i * 4 + j
          : direction === "right" ? i * 4 + (3 - j)
          : direction === "up" ? j * 4 + i
          : (3 - j) * 4 + i;
        next[index] = merged[j];
      }
    }
    tiles = next;
    if (before !== tiles.join(",")) addTile();
    if (score > best) {
      best = score;
      localStorage.setItem("arcade-2048-best", best);
      document.getElementById("best-2048").textContent = best;
    }
    render();
    if (!won && tiles.includes(2048)) {
      won = true;
      result.textContent = "2048 달성! 계속해서 더 큰 타일에 도전할 수 있습니다.";
    }
    if (!canMove()) result.textContent = "게임 종료! 점수: " + score;
  }
  function restart() {
    tiles = Array(16).fill(0);
    score = 0;
    won = false;
    result.textContent = "";
    addTile(); addTile(); render();
  }
  document.getElementById("restart-2048").addEventListener("click", restart);
  document.addEventListener("keydown", event => {
    const map = { ArrowLeft:"left", ArrowRight:"right", ArrowUp:"up", ArrowDown:"down" };
    if (map[event.key]) { event.preventDefault(); move(map[event.key]); }
  });
  let start = null;
  board.addEventListener("touchstart", event => {
    const p = event.changedTouches[0]; start = {x:p.clientX, y:p.clientY};
  }, {passive:true});
  board.addEventListener("touchend", event => {
    if (!start) return;
    const p = event.changedTouches[0];
    const dx = p.clientX - start.x, dy = p.clientY - start.y;
    if (Math.max(Math.abs(dx), Math.abs(dy)) >= 24)
      move(Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "right":"left") : (dy > 0 ? "down":"up"));
  }, {passive:true});
  restart();
})();
