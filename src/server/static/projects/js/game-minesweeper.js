(function () {
  "use strict";
  const game = window.ArcadeGame;
  const $ = id => document.getElementById(id);
  const board = $("board-mines");
  const scroller = $("mines-scroll");
  const flagButton = $("flag-mode");
  const SAVE_KEY = "arcade-mines-game", STATS_KEY = "arcade-mines-stats", LEVEL_KEY = "arcade-mines-level";
  const LEVELS = {
    easy: { name: "초급", columns: 9, rows: 9, mines: 10 },
    normal: { name: "중급", columns: 16, rows: 16, mines: 40 },
    hard: { name: "고급", columns: 30, rows: 16, mines: 99 }
  };
  const LONG_PRESS_MS = 400;
  const SHAKE = 20; // px a held finger may tremble; a real scroll cancels the pointer anyway

  let level = game.read(LEVEL_KEY, "easy");
  if (!LEVELS[level]) level = "easy";
  let columns = 9, rows = 9;
  let cells = [];        // {mine, open, flag, count, button}
  let placed = false, over = false, flagMode = false;
  let stats = game.read(STATS_KEY, {}) || {};
  const clock = game.clock($("mine-time"));

  function levelStats() {
    return stats[level] || (stats[level] = { plays: 0, wins: 0, best: 0 });
  }
  function showStats() {
    const own = levelStats();
    $("mine-best").textContent = own.best ? game.formatTime(own.best) : "-";
    $("mine-wins").textContent = own.wins + "/" + own.plays;
  }

  function neighbors(index) {
    const row = Math.floor(index / columns), column = index % columns, out = [];
    for (let r = Math.max(0, row - 1); r <= Math.min(rows - 1, row + 1); r++) {
      for (let c = Math.max(0, column - 1); c <= Math.min(columns - 1, column + 1); c++) {
        if (r !== row || c !== column) out.push(r * columns + c);
      }
    }
    return out;
  }
  function countMines() {
    cells.forEach((cell, index) => { cell.count = neighbors(index).filter(i => cells[i].mine).length; });
  }
  // Mines are laid after the first click, away from it, so it always opens an area.
  function placeMines(first) {
    const safe = new Set([first, ...neighbors(first)]);
    const spots = game.shuffle(cells.map((_, index) => index).filter(index => !safe.has(index)));
    spots.slice(0, LEVELS[level].mines).forEach(index => { cells[index].mine = true; });
    countMines();
    placed = true;
  }

  function paint(index) {
    const cell = cells[index], button = cell.button;
    let state = "closed", label = "닫힌 칸";
    if (cell.open && cell.mine) { state = "mine"; label = "지뢰"; }
    else if (cell.open) { state = "open"; label = cell.count ? "숫자 " + cell.count : "빈칸"; }
    else if (over && cell.flag && !cell.mine) { state = "wrong"; label = "잘못 꽂은 깃발"; }
    else if (cell.flag) { state = "flag"; label = "깃발"; }
    button.className = "mine-cell is-" + state + (cell.exploded ? " is-exploded" : "");
    button.textContent = state === "open" && cell.count ? cell.count : "";
    if (state === "open" && cell.count) button.dataset.count = cell.count;
    else delete button.dataset.count;
    button.setAttribute("aria-label", (Math.floor(index / columns) + 1) + "행 " + (index % columns + 1) + "열, " + label);
  }

  function resize() {
    // Whole pixels keep the grid lines even. Small screens scroll sideways past 28px cells.
    const smallest = window.matchMedia("(pointer: coarse)").matches ? 28 : 23;
    const size = Math.max(smallest, Math.min(36, Math.floor((scroller.clientWidth - 2) / columns)));
    board.style.setProperty("--mine-size", size + "px");
  }

  function build(wide, high) {
    columns = wide; rows = high;
    board.textContent = "";
    board.style.setProperty("--columns", columns);
    board.setAttribute("aria-rowcount", rows);
    board.setAttribute("aria-colcount", columns);
    cells = [];
    for (let r = 0; r < rows; r++) {
      const row = document.createElement("div");
      row.className = "mine-row";
      row.setAttribute("role", "row");
      for (let c = 0; c < columns; c++) {
        const button = document.createElement("button");
        button.type = "button";
        button.setAttribute("role", "gridcell");
        button.tabIndex = r || c ? -1 : 0;
        row.appendChild(button);
        cells.push({ mine: false, open: false, flag: false, count: 0, button: button });
      }
      board.appendChild(row);
    }
    resize();
  }

  function showMinesLeft() {
    $("mines-left").textContent = LEVELS[level].mines - cells.filter(cell => cell.flag).length;
  }

  function save() {
    if (!placed || over) { game.remove(SAVE_KEY); return; }
    const bits = key => cells.map(cell => cell[key] ? "1" : "0").join("");
    game.write(SAVE_KEY, { level, columns, rows, seconds: clock.seconds, mine: bits("mine"), open: bits("open"), flag: bits("flag") });
  }

  function restart() {
    const size = LEVELS[level];
    scroller.parentElement.dataset.level = level; // sets how wide the panel is
    // On a narrow screen the 30x16 board stands upright: scrolling down beats scrolling sideways.
    const upright = size.columns > size.rows && scroller.clientWidth < 600;
    placed = false; over = false;
    clock.stop(); clock.set(0);
    build(upright ? size.rows : size.columns, upright ? size.columns : size.rows);
    cells.forEach((_, index) => paint(index));
    scroller.scrollLeft = 0;
    game.result("");
    showMinesLeft();
    showStats();
    save();
  }

  function finish(won, exploded) {
    over = true;
    clock.stop();
    const own = levelStats(), name = LEVELS[level].name;
    if (won) {
      const seconds = Math.max(1, clock.seconds);
      const record = !own.best || seconds < own.best;
      own.wins++;
      if (record) own.best = seconds;
      cells.forEach(cell => { if (cell.mine) cell.flag = true; });
      game.result("클리어! " + name + " " + game.speakTime(seconds) + (record ? ", 최고 기록입니다." : ""),
        { share: { tool: "game-minesweeper", text: "지뢰찾기 " + name + " " + game.speakTime(seconds) + " 클리어" } });
    } else {
      cells[exploded].exploded = true;
      cells.forEach(cell => { if (cell.mine && !cell.flag) cell.open = true; });
      game.result("지뢰 폭발! 새 게임으로 다시 도전하세요.");
    }
    game.write(STATS_KEY, stats);
    cells.forEach((_, index) => paint(index));
    showMinesLeft();
    showStats();
  }

  // Opens the given cells and, from every empty one, the area around it.
  function open(list) {
    game.result("");
    if (!placed) {
      placeMines(list[0]);
      levelStats().plays++;
      game.write(STATS_KEY, stats);
      showStats();
      game.track("game-minesweeper", "play");
    }
    clock.start();
    const queue = list.slice();
    let opened = 0;
    while (queue.length) {
      const index = queue.pop(), cell = cells[index];
      if (cell.open || cell.flag) continue;
      cell.open = true;
      if (cell.mine) { finish(false, index); save(); return; }
      opened++;
      paint(index);
      if (!cell.count) queue.push(...neighbors(index));
    }
    if (cells.every(cell => cell.mine || cell.open)) finish(true);
    else if (opened) game.announce(list.length === 1 && opened === 1 ? "숫자 " + cells[list[0]].count : opened + "칸을 열었습니다.");
    save();
  }

  function toggleFlag(index) {
    const cell = cells[index];
    if (over || cell.open) return;
    if (placed) clock.start();
    cell.flag = !cell.flag;
    paint(index);
    showMinesLeft();
    game.announce(cell.flag ? "깃발을 꽂았습니다." : "깃발을 뺐습니다.");
    save();
  }

  // On an open number with all its flags set, opens the rest around it.
  function openAround(index) {
    const around = neighbors(index);
    if (!cells[index].count || around.filter(i => cells[i].flag).length !== cells[index].count) return;
    const closed = around.filter(i => !cells[i].open && !cells[i].flag);
    if (closed.length) open(closed);
  }

  function press(index) {
    if (over) return;
    if (cells[index].open) openAround(index);
    else if (flagMode) toggleFlag(index);
    else if (!cells[index].flag) open([index]);
  }

  const indexOf = target => cells.findIndex(cell => cell.button === target.closest("button"));

  // A long press flags on touch screens. iOS Safari sends no contextmenu for it,
  // Android sends one as well, and either may or may not send a click afterwards.
  let pressTimer = null, pressedAt = null, longPressed = false, touchedAt = 0;
  const cancelPress = () => { clearTimeout(pressTimer); pressedAt = null; };
  board.addEventListener("pointerdown", event => {
    cancelPress();
    longPressed = false;
    touchedAt = 0;
    if (event.pointerType === "mouse" || !event.isPrimary) return;
    touchedAt = event.timeStamp;
    const index = indexOf(event.target);
    if (index < 0) return;
    pressedAt = { x: event.clientX, y: event.clientY };
    pressTimer = setTimeout(() => {
      longPressed = true;
      toggleFlag(index);
      if (navigator.vibrate) navigator.vibrate(20);
    }, LONG_PRESS_MS);
  });
  board.addEventListener("pointermove", event => {
    if (pressedAt && Math.hypot(event.clientX - pressedAt.x, event.clientY - pressedAt.y) > SHAKE) cancelPress();
  });
  ["pointerup", "pointercancel", "pointerleave"].forEach(type => board.addEventListener(type, cancelPress));
  board.addEventListener("contextmenu", event => {
    event.preventDefault();
    const index = indexOf(event.target);
    if (longPressed || index < 0) return;
    cancelPress();
    longPressed = event.pointerType === "touch"; // ignore a click that may follow
    toggleFlag(index);
  });
  board.addEventListener("click", event => {
    const index = indexOf(event.target);
    // Holding a cell means "flag it". Even when that failed, letting go must not open it.
    const held = longPressed || (touchedAt && event.timeStamp - touchedAt > LONG_PRESS_MS);
    longPressed = false;
    touchedAt = 0;
    // detail 0 is a keyboard click, which never follows a press.
    if (index < 0 || (held && event.detail)) return;
    press(index);
  });
  board.addEventListener("keydown", event => {
    if (event.key.toLowerCase() !== "f" || event.ctrlKey || event.metaKey || event.altKey) return;
    const index = indexOf(event.target);
    if (index >= 0) { event.preventDefault(); toggleFlag(index); }
  });
  game.gridKeys(board, () => columns);

  flagButton.addEventListener("click", () => {
    flagMode = !flagMode;
    flagButton.setAttribute("aria-pressed", String(flagMode));
  });
  $("restart-mines").addEventListener("click", restart);
  const picker = game.choice($("mine-levels"), level, value => {
    level = value;
    game.write(LEVEL_KEY, level);
    restart();
  });
  window.addEventListener("resize", resize);
  // Keeps the clock of a game that is left open.
  document.addEventListener("visibilitychange", () => { if (document.hidden) save(); });
  window.addEventListener("pagehide", save);

  function restore() {
    const saved = game.read(SAVE_KEY, null);
    const size = saved && LEVELS[saved.level];
    if (!size || saved.columns * saved.rows !== size.columns * size.rows) return false;
    if (["mine", "open", "flag"].some(key => typeof saved[key] !== "string" || saved[key].length !== size.columns * size.rows)) return false;
    level = saved.level;
    picker.set(level);
    scroller.parentElement.dataset.level = level;
    build(saved.columns, saved.rows);
    cells.forEach((cell, index) => ["mine", "open", "flag"].forEach(key => { cell[key] = saved[key][index] === "1"; }));
    countMines();
    placed = true;
    cells.forEach((_, index) => paint(index));
    clock.set(Number(saved.seconds) || 0);
    showMinesLeft();
    showStats();
    game.result("하던 게임을 이어서 합니다.");
    return true;
  }

  if (!restore()) restart();
})();
