(function () {
  "use strict";

  const result = document.getElementById("game-result");
  const announce = (message) => { result.textContent = message; };

  document.querySelectorAll(".arcade-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      document.querySelectorAll(".arcade-tab").forEach((item) => {
        item.classList.toggle("is-active", item === tab);
        item.setAttribute("aria-selected", item === tab ? "true" : "false");
      });
      document.querySelectorAll(".arcade-panel").forEach((panel) => {
        const active = panel.id === "game-" + tab.dataset.game;
        panel.hidden = !active;
        panel.classList.toggle("is-active", active);
      });
      announce("");
    });
  });

  // 2048
  const board2048 = document.getElementById("board-2048");
  const score2048 = document.getElementById("score-2048");
  const best2048 = document.getElementById("best-2048");
  let tiles2048 = [];
  let score = 0;
  let best = Number(localStorage.getItem("arcade-2048-best") || 0);
  best2048.textContent = best;

  function addTile() {
    const empty = [];
    tiles2048.forEach((value, index) => { if (!value) empty.push(index); });
    if (!empty.length) return;
    const index = empty[Math.floor(Math.random() * empty.length)];
    tiles2048[index] = Math.random() < 0.9 ? 2 : 4;
  }

  function render2048() {
    board2048.innerHTML = "";
    tiles2048.forEach((value) => {
      const tile = document.createElement("div");
      tile.className = "tile-2048";
      tile.dataset.value = value || "";
      tile.textContent = value || "";
      board2048.appendChild(tile);
    });
    score2048.textContent = score;
  }

  function slideLine(line) {
    const compact = line.filter(Boolean);
    const output = [];
    for (let i = 0; i < compact.length; i++) {
      if (compact[i] === compact[i + 1]) {
        const merged = compact[i] * 2;
        output.push(merged);
        score += merged;
        i++;
      } else {
        output.push(compact[i]);
      }
    }
    while (output.length < 4) output.push(0);
    return output;
  }

  function move2048(direction) {
    const before = tiles2048.join(",");
    const next = Array(16).fill(0);
    for (let i = 0; i < 4; i++) {
      let line = [];
      for (let j = 0; j < 4; j++) {
        const index = direction === "left" ? i * 4 + j
          : direction === "right" ? i * 4 + (3 - j)
          : direction === "up" ? j * 4 + i
          : (3 - j) * 4 + i;
        line.push(tiles2048[index]);
      }
      const slid = slideLine(line);
      for (let j = 0; j < 4; j++) {
        const index = direction === "left" ? i * 4 + j
          : direction === "right" ? i * 4 + (3 - j)
          : direction === "up" ? j * 4 + i
          : (3 - j) * 4 + i;
        next[index] = slid[j];
      }
    }
    tiles2048 = next;
    if (before !== tiles2048.join(",")) addTile();
    if (score > best) {
      best = score;
      localStorage.setItem("arcade-2048-best", best);
      best2048.textContent = best;
    }
    render2048();
    if (!canMove2048()) announce("2048 게임 종료! 점수: " + score);
  }

  function canMove2048() {
    if (tiles2048.includes(0)) return true;
    for (let r = 0; r < 4; r++) {
      for (let c = 0; c < 4; c++) {
        const i = r * 4 + c;
        if (c < 3 && tiles2048[i] === tiles2048[i + 1]) return true;
        if (r < 3 && tiles2048[i] === tiles2048[i + 4]) return true;
      }
    }
    return false;
  }

  function restart2048() {
    score = 0;
    tiles2048 = Array(16).fill(0);
    addTile();
    addTile();
    announce("");
    render2048();
  }

  document.getElementById("restart-2048").addEventListener("click", restart2048);
  document.addEventListener("keydown", (event) => {
    const map = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" };
    if (!document.getElementById("game-2048").classList.contains("is-active")) return;
    if (map[event.key]) {
      event.preventDefault();
      move2048(map[event.key]);
    }
  });

  let touchStart = null;
  board2048.addEventListener("touchstart", (event) => {
    const point = event.changedTouches[0];
    touchStart = { x: point.clientX, y: point.clientY };
  }, { passive: true });
  board2048.addEventListener("touchend", (event) => {
    if (!touchStart) return;
    const point = event.changedTouches[0];
    const dx = point.clientX - touchStart.x;
    const dy = point.clientY - touchStart.y;
    if (Math.max(Math.abs(dx), Math.abs(dy)) < 24) return;
    move2048(Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "right" : "left") : (dy > 0 ? "down" : "up"));
  }, { passive: true });

  // Minesweeper
  const mineBoard = document.getElementById("board-mines");
  const mineCount = 10;
  let mineCells = [];
  let mineTimer = null;
  let mineElapsed = 0;
  let mineStarted = false;
  let mineGameOver = false;

  function restartMines() {
    clearInterval(mineTimer);
    mineTimer = null;
    mineElapsed = 0;
    mineStarted = false;
    mineGameOver = false;
    document.getElementById("mine-time").textContent = "0";
    document.getElementById("mines-left").textContent = mineCount;
    mineCells = Array.from({ length: 81 }, (_, index) => ({ index, mine: false, open: false, flag: false }));
    let placed = 0;
    while (placed < mineCount) {
      const i = Math.floor(Math.random() * 81);
      if (!mineCells[i].mine) { mineCells[i].mine = true; placed++; }
    }
    renderMines();
    announce("");
  }

  function mineNeighbors(index) {
    const row = Math.floor(index / 9);
    const col = index % 9;
    const neighbors = [];
    for (let dr = -1; dr <= 1; dr++) {
      for (let dc = -1; dc <= 1; dc++) {
        if (!dr && !dc) continue;
        const r = row + dr;
        const c = col + dc;
        if (r >= 0 && r < 9 && c >= 0 && c < 9) neighbors.push(r * 9 + c);
      }
    }
    return neighbors;
  }

  function adjacentMines(index) {
    return mineNeighbors(index).filter((i) => mineCells[i].mine).length;
  }

  function startMineTimer() {
    if (mineStarted) return;
    mineStarted = true;
    mineTimer = setInterval(() => {
      mineElapsed++;
      document.getElementById("mine-time").textContent = mineElapsed;
    }, 1000);
  }

  function openMine(index) {
    if (mineGameOver) return;
    const cell = mineCells[index];
    if (cell.open || cell.flag) return;
    startMineTimer();
    cell.open = true;
    if (cell.mine) {
      mineGameOver = true;
      clearInterval(mineTimer);
      mineCells.forEach((item) => { if (item.mine) item.open = true; });
      announce("지뢰 폭발! 새 게임으로 다시 도전하세요.");
    } else if (adjacentMines(index) === 0) {
      mineNeighbors(index).forEach(openMine);
    }
    if (!mineGameOver && mineCells.every((item) => item.mine || item.open)) {
      mineGameOver = true;
      clearInterval(mineTimer);
      announce("클리어! " + mineElapsed + "초 만에 지뢰를 모두 찾았습니다.");
    }
    renderMines();
  }

  function toggleFlag(index) {
    if (mineGameOver || mineCells[index].open) return;
    mineCells[index].flag = !mineCells[index].flag;
    const flags = mineCells.filter((item) => item.flag).length;
    document.getElementById("mines-left").textContent = mineCount - flags;
    renderMines();
  }

  function renderMines() {
    mineBoard.innerHTML = "";
    mineCells.forEach((cell) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "mine-cell";
      if (cell.open) {
        button.classList.add("is-open");
        button.textContent = cell.mine ? "💣" : (adjacentMines(cell.index) || "");
      } else if (cell.flag) {
        button.textContent = "🚩";
      }
      button.addEventListener("click", () => openMine(cell.index));
      button.addEventListener("contextmenu", (event) => {
        event.preventDefault();
        toggleFlag(cell.index);
      });
      let pressTimer;
      button.addEventListener("touchstart", () => {
        pressTimer = setTimeout(() => toggleFlag(cell.index), 500);
      }, { passive: true });
      button.addEventListener("touchend", () => clearTimeout(pressTimer));
      mineBoard.appendChild(button);
    });
  }
  document.getElementById("restart-mines").addEventListener("click", restartMines);

  // Memory
  const memoryBoard = document.getElementById("board-memory");
  const symbols = ["★", "●", "▲", "◆", "☀", "☾", "♥", "✚"];
  let memoryCards = [];
  let memoryOpen = [];
  let memoryMatched = new Set();
  let memoryMoves = 0;
  let memoryLocked = false;
  let memoryBest = Number(localStorage.getItem("arcade-memory-best") || 0);

  function updateMemoryBest() {
    document.getElementById("memory-best").textContent = memoryBest ? memoryBest : "-";
  }

  function restartMemory() {
    memoryCards = [...symbols, ...symbols].sort(() => Math.random() - 0.5);
    memoryOpen = [];
    memoryMatched = new Set();
    memoryMoves = 0;
    memoryLocked = false;
    document.getElementById("memory-moves").textContent = "0";
    announce("");
    renderMemory();
  }

  function renderMemory() {
    memoryBoard.innerHTML = "";
    memoryCards.forEach((symbol, index) => {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "memory-card";
      card.dataset.memory = index;
      card.textContent = symbol;
      if (memoryMatched.has(index)) card.classList.add("is-matched");
      else if (!memoryOpen.includes(index)) card.classList.add("is-hidden");
      card.addEventListener("click", () => flipMemory(index));
      memoryBoard.appendChild(card);
    });
  }

  function flipMemory(index) {
    if (memoryLocked || memoryOpen.includes(index)) return;
    const card = document.querySelector('[data-memory="' + index + '"]');
    if (card.classList.contains("is-matched")) return;
    card.classList.remove("is-hidden");
    memoryOpen.push(index);
    if (memoryOpen.length === 2) {
      memoryMoves++;
      document.getElementById("memory-moves").textContent = memoryMoves;
      const [a, b] = memoryOpen;
      if (memoryCards[a] === memoryCards[b]) {
        memoryMatched.add(a);
        memoryMatched.add(b);
        document.querySelector('[data-memory="' + a + '"]').classList.add("is-matched");
        document.querySelector('[data-memory="' + b + '"]').classList.add("is-matched");
        memoryOpen = [];
        if (document.querySelectorAll(".memory-card.is-matched").length === 16) {
          if (!memoryBest || memoryMoves < memoryBest) {
            memoryBest = memoryMoves;
            localStorage.setItem("arcade-memory-best", memoryBest);
          }
          updateMemoryBest();
          announce("모두 완성했습니다! " + memoryMoves + "번 이동");
        }
      } else {
        memoryLocked = true;
        setTimeout(() => {
          memoryOpen.forEach((openIndex) => {
            document.querySelector('[data-memory="' + openIndex + '"]').classList.add("is-hidden");
          });
          memoryOpen = [];
          memoryLocked = false;
        }, 650);
      }
    }
  }
  document.getElementById("restart-memory").addEventListener("click", restartMemory);

  restart2048();
  restartMines();
  updateMemoryBest();
  restartMemory();
})();
