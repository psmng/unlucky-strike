(function () {
  "use strict";
  const board = document.getElementById("board-mines");
  const result = document.getElementById("game-result");
  const mineCount = 10;
  let cells = [], timer = null, pressTimer = null, longPressed = false, elapsed = 0, started = false, over = false;

  function restart() {
    clearInterval(timer); timer = null; elapsed = 0; started = false; over = false;
    document.getElementById("mine-time").textContent = "0";
    document.getElementById("mines-left").textContent = mineCount;
    result.textContent = "";
    cells = Array.from({length:81}, (_,index) => ({index,mine:false,open:false,flag:false}));
    let placed = 0;
    while (placed < mineCount) {
      const i = Math.floor(Math.random() * 81);
      if (!cells[i].mine) { cells[i].mine = true; placed++; }
    }
    render();
  }
  function neighbors(index) {
    const r = Math.floor(index / 9), c = index % 9, out = [];
    for (let dr=-1; dr<=1; dr++) for (let dc=-1; dc<=1; dc++) {
      if (!dr && !dc) continue;
      const rr=r+dr, cc=c+dc;
      if (rr>=0 && rr<9 && cc>=0 && cc<9) out.push(rr*9+cc);
    }
    return out;
  }
  function adjacent(index) {
    return neighbors(index).filter(i => cells[i].mine).length;
  }
  function startTimer() {
    if (started) return;
    started = true;
    timer = setInterval(() => {
      elapsed++;
      document.getElementById("mine-time").textContent = elapsed;
    }, 1000);
  }
  function open(index) {
    if (over) return;
    const cell = cells[index];
    if (cell.open || cell.flag) return;
    if (!started && cell.mine) {
      // The first click is always safe: move the mine to the first free cell.
      cell.mine = false;
      cells.find(item => !item.mine && item.index !== index).mine = true;
    }
    startTimer(); cell.open = true;
    if (cell.mine) {
      over = true; clearInterval(timer);
      cells.forEach(item => { if (item.mine) item.open = true; });
      result.textContent = "지뢰 폭발! 새 게임으로 다시 도전하세요.";
    } else if (!adjacent(index)) {
      neighbors(index).forEach(open);
    }
    if (!over && cells.every(item => item.mine || item.open)) {
      over = true; clearInterval(timer);
      result.textContent = "클리어! " + elapsed + "초";
    }
    render();
  }
  function toggleFlag(index) {
    if (over || cells[index].open) return;
    cells[index].flag = !cells[index].flag;
    document.getElementById("mines-left").textContent =
      mineCount - cells.filter(item => item.flag).length;
    render();
  }
  function render() {
    board.innerHTML = "";
    cells.forEach(cell => {
      const button = document.createElement("button");
      button.type = "button"; button.className = "mine-cell";
      if (cell.open) {
        button.classList.add("is-open");
        button.textContent = cell.mine ? "💣" : (adjacent(cell.index) || "");
      } else if (cell.flag) button.textContent = "🚩";
      button.addEventListener("click", () => {
        if (longPressed) { longPressed = false; return; }
        open(cell.index);
      });
      // Long press flags on touch screens (iOS Safari has no contextmenu).
      button.addEventListener("touchstart", () => {
        longPressed = false;
        clearTimeout(pressTimer);
        pressTimer = setTimeout(() => { longPressed = true; toggleFlag(cell.index); }, 450);
      }, {passive:true});
      ["touchend", "touchmove", "touchcancel"].forEach(type =>
        button.addEventListener(type, () => clearTimeout(pressTimer), {passive:true}));
      button.addEventListener("contextmenu", event => {
        event.preventDefault();
        if (longPressed) return;
        toggleFlag(cell.index);
      });
      board.appendChild(button);
    });
  }
  document.getElementById("restart-mines").addEventListener("click", restart);
  board.addEventListener("contextmenu", event => event.preventDefault());
  restart();
})();
