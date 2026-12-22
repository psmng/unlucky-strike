(function () {
  "use strict";
  const game = window.ArcadeGame;
  const $ = id => document.getElementById(id);
  const board = $("solitaire-board");
  const SAVE_KEY = "arcade-solitaire-game", STATS_KEY = "arcade-solitaire-stats", DRAW_KEY = "arcade-solitaire-draw";
  const BEST_KEYS = { 1: "arcade-solitaire-best", 3: "arcade-solitaire-best-3" };
  // U+FE0E keeps phones from drawing the suits as emoji.
  const SUITS = ["♠", "♥", "♦", "♣"].map(suit => suit + "\uFE0E");
  const SUIT_NAMES = ["스페이드", "하트", "다이아몬드", "클로버"];
  const RANKS = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"];
  const PILES = ["stock", "waste", "f0", "f1", "f2", "f3", "t0", "t1", "t2", "t3", "t4", "t5", "t6"];
  // The board column each pile of the top row stands in.
  const TOP_COLUMNS = { stock: 0, waste: 1, f0: 3, f1: 4, f2: 5, f3: 6 };
  const HISTORY_SAVED = 60, AUTO_MS = 90, MOVE_MS = 160;
  // Fingers slip while tapping: a short drag that ends nowhere still counts as a tap.
  const DRAG_START = { mouse: 6, touch: 10 }, TAP_SLIP = 24;

  // A card is a number 0-51: suit * 13 + rank (0 = ace).
  const suitOf = card => Math.floor(card / 13);
  const rankOf = card => card % 13;
  const isRed = card => suitOf(card) === 1 || suitOf(card) === 2;
  const nameOf = card => SUIT_NAMES[suitOf(card)] + " " + RANKS[rankOf(card)];

  let draw = game.read(DRAW_KEY, 1) === 3 ? 3 : 1;
  let state = null;       // {stock, waste, foundations, tableau: [{down, up}], moves}
  let history = [];       // earlier states as JSON
  let selected = null;    // {pile, index} index counts the face-up cards of the pile
  let hinted = null;      // {from: {pile, index}, to: pile}
  let focusKey = "stock"; // the one tab stop on the board
  let finished = false, counted = false, autoTimer = null;
  let stats = game.read(STATS_KEY, {}) || {};
  const clock = game.clock($("solitaire-time"));

  const ownStats = () => stats[draw] || (stats[draw] = { plays: 0, wins: 0 });
  const best = () => Number(game.read(BEST_KEYS[draw], 0)) || 0;
  const last = list => list[list.length - 1];

  function deal() {
    const deck = game.shuffle(Array.from({ length: 52 }, (_, card) => card));
    const tableau = Array.from({ length: 7 }, (_, column) => {
      const cards = deck.splice(0, column + 1);
      return { down: cards.slice(0, -1), up: cards.slice(-1) };
    });
    return { stock: deck, waste: [], foundations: [[], [], [], []], tableau: tableau, moves: 0 };
  }

  // Face-up cards of a pile that can be picked, bottom to top.
  function pileCards(pile) {
    if (pile === "waste") return state.waste.slice(-1);
    if (pile[0] === "f") return state.foundations[pile[1]].slice(-1);
    if (pile[0] === "t") return state.tableau[pile[1]].up;
    return [];
  }
  const cardsFrom = from => pileCards(from.pile).slice(from.index);

  function accepts(pile, cards) {
    if (!cards.length) return false;
    const first = cards[0];
    if (pile[0] === "f") {
      const suit = Number(pile[1]);
      return cards.length === 1 && suitOf(first) === suit && rankOf(first) === state.foundations[suit].length;
    }
    if (pile[0] === "t") {
      const up = state.tableau[pile[1]].up;
      if (!up.length) return rankOf(first) === 12;
      const top = last(up);
      return rankOf(top) === rankOf(first) + 1 && isRed(top) !== isRed(first);
    }
    return false;
  }
  const canMove = (from, to) => from.pile !== to && accepts(to, cardsFrom(from));

  // ---- changing the state ----

  function begin() {
    history.push(JSON.stringify(state));
    selected = null;
    hinted = null;
    state.moves++;
    clock.start();
    if (!counted) {
      counted = true;
      ownStats().plays++;
      game.write(STATS_KEY, stats);
      game.track("game-solitaire", "play");
    }
    game.result("");
  }
  function move(from, to) {
    const cards = cardsFrom(from);
    begin();
    if (from.pile === "waste") state.waste.pop();
    else if (from.pile[0] === "f") state.foundations[from.pile[1]].pop();
    else {
      const column = state.tableau[from.pile[1]];
      column.up.splice(from.index);
      if (!column.up.length && column.down.length) column.up.push(column.down.pop());
    }
    if (to[0] === "f") state.foundations[to[1]].push(cards[0]);
    else state.tableau[to[1]].up.push(...cards);
    focusKey = to + ":" + (pileCards(to).length - 1);
    game.announce(nameOf(cards[0]) + " 카드를 " + towards(to) + " 옮겼습니다.");
    if (state.foundations.every(pile => pile.length === 13)) win();
  }
  function turnStock() {
    if (!state.stock.length && !state.waste.length) return;
    begin();
    if (state.stock.length) {
      for (let i = 0; i < draw && state.stock.length; i++) state.waste.push(state.stock.pop());
      game.announce(nameOf(last(state.waste)) + ", 덱 " + state.stock.length + "장 남음");
    } else {
      state.stock = state.waste.reverse();
      state.waste = [];
      game.announce("덱을 다시 뒤집었습니다.");
    }
  }
  function undo() {
    if (!history.length || finished) return;
    stopAuto();
    const moves = state.moves;
    state = JSON.parse(history.pop());
    // Undoing is free play but still a move, so the record stays honest.
    state.moves = moves + 1;
    selected = null;
    hinted = null;
    game.result("");
    game.announce("한 수 되돌렸습니다.");
    render();
  }
  function win() {
    finished = true;
    stopAuto();
    clock.stop();
    ownStats().wins++;
    game.write(STATS_KEY, stats);
    const record = !best() || state.moves < best();
    if (record) game.write(BEST_KEYS[draw], state.moves);
    const summary = state.moves + "번 이동, " + game.speakTime(clock.seconds);
    game.result("솔리테어 완성! " + summary + (record ? ", 최고 기록입니다." : ""),
      { share: { tool: "game-solitaire", text: "솔리테어 " + draw + "장 넘기기 " + summary + " 완성" } });
  }

  // The best place for a card: its foundation first, then another column.
  function bestTarget(from) {
    const targets = PILES.filter(pile => canMove(from, pile));
    const foundation = targets.find(pile => pile[0] === "f");
    if (foundation && from.pile[0] !== "f") return foundation;
    const column = targets.filter(pile => pile[0] === "t");
    const filled = column.find(pile => state.tableau[pile[1]].up.length);
    if (filled) return filled;
    // A king that already starts its column gains nothing from another empty one.
    const pointless = from.pile[0] === "t" && from.index === 0 && !state.tableau[from.pile[1]].down.length;
    return pointless ? null : column[0] || null;
  }

  // ---- hint and automatic finish ----

  // Deck cards that can come up without playing any other deck card.
  function reachableStock() {
    const order = state.waste.concat(state.stock.slice().reverse());
    const seen = new Set();
    if (state.waste.length) seen.add(last(state.waste));
    for (const start of [state.waste.length, 0]) {
      for (let i = start + draw - 1; i < order.length; i += draw) seen.add(order[i]);
      if (order.length > start) seen.add(last(order));
    }
    return Array.from(seen);
  }
  function findHint() {
    const columns = PILES.filter(pile => pile[0] === "t");
    const home = pile => PILES.find(to => to[0] === "f" && canMove({ pile: pile, index: pileCards(pile).length - 1 }, to));
    // 1. Moves that turn over a hidden card, most hidden cards first.
    const hidden = columns.filter(pile => state.tableau[pile[1]].down.length)
      .sort((a, b) => state.tableau[b[1]].down.length - state.tableau[a[1]].down.length);
    for (const pile of hidden) {
      const from = { pile: pile, index: 0 };
      const to = bestTarget(from);
      if (to) return { from: from, to: to };
    }
    // 2. Cards that can go home.
    for (const pile of columns.concat("waste")) {
      const to = pileCards(pile).length && home(pile);
      if (to) return { from: { pile: pile, index: pileCards(pile).length - 1 }, to: to };
    }
    // 3. The open deck card.
    if (state.waste.length) {
      const from = { pile: "waste", index: 0 }, to = bestTarget(from);
      if (to) return { from: from, to: to };
    }
    // 4. Part of a column, when that frees a card that can go home.
    for (const pile of columns) {
      const up = state.tableau[pile[1]].up;
      for (let index = 1; index < up.length; index++) {
        const under = up[index - 1];
        if (rankOf(under) !== state.foundations[suitOf(under)].length) continue;
        const to = columns.find(target => canMove({ pile: pile, index: index }, target));
        if (to) return { from: { pile: pile, index: index }, to: to };
      }
    }
    // 5. A deck card that is still to come.
    const useful = reachableStock().some(card => PILES.some(pile => accepts(pile, [card])));
    return useful ? { from: { pile: "stock", index: 0 }, to: null } : null;
  }
  function showHint() {
    if (finished) return;
    stopAuto();
    selected = null;
    hinted = findHint();
    if (!hinted) game.result("도움이 될 만한 수가 보이지 않습니다. 되돌리기나 새 게임을 이용하세요.");
    else if (hinted.from.pile === "stock") game.result("덱을 넘겨 보세요.");
    else game.result(nameOf(cardsFrom(hinted.from)[0]) + " 카드를 " + towards(hinted.to) + " 옮길 수 있습니다.");
    render();
  }

  // With every card face up the rest is routine. Three at a time, the deck must be empty as well.
  function canFinish() {
    return !finished && state.tableau.every(column => !column.down.length) &&
      (draw === 1 || (!state.stock.length && !state.waste.length));
  }
  function stopAuto() { clearInterval(autoTimer); autoTimer = null; }
  function autoFinish() {
    if (!canFinish() || autoTimer) return;
    autoTimer = setInterval(() => {
      for (const pile of PILES) {
        if (pile[0] === "f" || pile === "stock") continue;
        const from = { pile: pile, index: pileCards(pile).length - 1 };
        const to = from.index >= 0 && PILES.find(target => target[0] === "f" && canMove(from, target));
        if (to) { move(from, to); render(); return; }
      }
      turnStock();
      render();
    }, AUTO_MS);
  }

  // ---- drawing ----

  function pileName(pile) {
    if (pile === "stock") return "덱";
    if (pile === "waste") return "덱에서 넘긴 카드";
    return pile[0] === "f" ? SUIT_NAMES[pile[1]] + " 기본 팩" : (Number(pile[1]) + 1) + "번째 줄";
  }
  const towards = pile => pileName(pile) + (pile[0] === "f" ? "으로" : "로");
  function faceUp(card, tag) {
    const element = document.createElement(tag);
    element.className = "sol-card" + (isRed(card) ? " is-red" : "");
    element.dataset.card = card;
    const corner = document.createElement("span"), pip = document.createElement("span");
    corner.className = "sol-corner";
    corner.textContent = RANKS[rankOf(card)] + SUITS[suitOf(card)];
    pip.className = "sol-pip";
    pip.textContent = rankOf(card) > 9 ? RANKS[rankOf(card)] : SUITS[suitOf(card)];
    element.append(corner, pip);
    if (tag !== "button") element.setAttribute("aria-hidden", "true");
    return element;
  }
  function button(key, className, label) {
    const element = document.createElement("button");
    element.className = className;
    asButton(element, key, label);
    return element;
  }
  function asButton(element, key, label) {
    element.type = "button";
    element.dataset.key = key;
    element.setAttribute("aria-label", label);
  }

  function drawPile(pile) {
    const wrapper = document.createElement("div");
    wrapper.className = "sol-pile";
    wrapper.dataset.pile = pile;
    if (pile === "stock") {
      const count = state.stock.length;
      const element = button("stock", count ? "sol-card is-down" : "sol-card is-empty",
        count ? "덱 넘기기, " + count + "장 남음" : state.waste.length ? "덱 다시 뒤집기" : "덱, 비어 있음");
      element.textContent = count || !state.waste.length ? "" : "↻";
      wrapper.appendChild(element);
      return wrapper;
    }

    wrapper.setAttribute("role", "group");
    const down = pile[0] === "t" ? state.tableau[pile[1]].down : [];
    wrapper.setAttribute("aria-label", pileName(pile) + (down.length ? ", 뒤집힌 카드 " + down.length + "장" : ""));
    down.forEach(card => {
      const element = document.createElement("span");
      element.className = "sol-card is-down";
      element.dataset.card = card;
      element.setAttribute("aria-hidden", "true");
      wrapper.appendChild(element);
    });

    // Cards under the top one are drawn too, so dragging it away uncovers them.
    if (pile === "waste") {
      const shown = state.waste.slice(draw === 3 ? -3 : -2);
      wrapper.classList.add(draw === 3 ? "is-fan" : "is-stack");
      shown.slice(0, -1).forEach(card => wrapper.appendChild(faceUp(card, "span")));
    } else if (pile[0] === "f") {
      wrapper.classList.add("is-stack");
      state.foundations[pile[1]].slice(-2, -1).forEach(card => wrapper.appendChild(faceUp(card, "span")));
    }

    const cards = pileCards(pile);
    cards.forEach((card, index) => {
      const element = faceUp(card, "button");
      asButton(element, pile + ":" + index, nameOf(card));
      element.classList.add("is-movable");
      if (selected && selected.pile === pile && index >= selected.index) {
        element.classList.add("is-selected");
        if (index === selected.index) element.setAttribute("aria-pressed", "true");
      }
      if (hinted && hinted.from.pile === pile && index >= hinted.from.index) element.classList.add("is-hinted");
      wrapper.appendChild(element);
    });
    if (!cards.length) {
      const element = button(pile + ":0", "sol-card is-empty", pile === "waste" ? "넘긴 카드 없음"
        : pile[0] === "f" ? "비어 있음, " + SUIT_NAMES[pile[1]] + " A 자리" : "빈 줄, 킹 자리");
      element.textContent = pile === "waste" ? "" : pile[0] === "f" ? SUITS[pile[1]] : "K";
      wrapper.appendChild(element);
    }
    const target = last(wrapper.querySelectorAll("button"));
    if ((selected && canMove(selected, pile)) || (hinted && hinted.to === pile)) target.classList.add("is-target");
    return wrapper;
  }

  function cardRects() {
    const rects = new Map();
    board.querySelectorAll("[data-card]").forEach(element => rects.set(element.dataset.card, element.getBoundingClientRect()));
    return rects;
  }
  // Slides every card that changed place from where it was (or where it was dropped).
  function slide(before) {
    if (game.reducedMotion || !board.animate) return;
    board.querySelectorAll("[data-card]").forEach(element => {
      const from = before.get(element.dataset.card);
      if (!from) return;
      const to = element.getBoundingClientRect();
      const x = from.left - to.left, y = from.top - to.top;
      if (Math.abs(x) < 2 && Math.abs(y) < 2) return;
      element.animate([
        { transform: "translate(" + x + "px," + y + "px)", zIndex: 5 },
        { transform: "none", zIndex: 5 }
      ], { duration: MOVE_MS, easing: "ease-out" });
    });
  }

  function render(droppedAt) {
    const before = cardRects();
    if (droppedAt) droppedAt.forEach((rect, card) => before.set(card, rect));
    const hadFocus = board.contains(document.activeElement);
    board.textContent = "";
    PILES.forEach(pile => board.appendChild(drawPile(pile)));
    slide(before);

    const buttons = Array.from(board.querySelectorAll("button"));
    const pileOfFocus = focusKey.split(":")[0];
    const stop = buttons.find(item => item.dataset.key === focusKey) ||
      last(buttons.filter(item => item.dataset.key.split(":")[0] === pileOfFocus)) || buttons[0];
    buttons.forEach(item => { item.tabIndex = item === stop ? 0 : -1; });
    if (hadFocus) stop.focus({ preventScroll: true });

    $("solitaire-moves").textContent = state.moves;
    $("solitaire-best").textContent = best() || "-";
    $("solitaire-wins").textContent = ownStats().wins + "/" + ownStats().plays;
    $("undo-solitaire").disabled = !history.length || finished;
    // Once the rest can finish by itself no hint is needed: the buttons trade places.
    const swap = canFinish() !== $("hint-solitaire").hidden;
    const pressed = document.activeElement === $("hint-solitaire") || document.activeElement === $("auto-solitaire");
    $("hint-solitaire").hidden = canFinish();
    $("auto-solitaire").hidden = !canFinish();
    $("hint-solitaire").disabled = finished;
    if (swap && pressed) (finished ? $("restart-solitaire") : canFinish() ? $("auto-solitaire") : $("hint-solitaire")).focus({ preventScroll: true });
    save();
  }

  function save() {
    if (finished || !counted) { game.remove(SAVE_KEY); return; }
    game.write(SAVE_KEY, { draw: draw, state: state, history: history.slice(-HISTORY_SAVED), seconds: clock.seconds });
  }

  // ---- input ----

  function press(key) {
    if (finished) return;
    stopAuto();
    focusKey = key;
    const [pile, position] = key.split(":");
    if (pile === "stock") { turnStock(); render(); return; }
    const here = { pile: pile, index: Number(position) };
    if (selected && selected.pile === pile && selected.index === here.index) {
      // A second click on the same card sends it to the best place.
      const to = bestTarget(selected);
      if (to) move(selected, to);
      else { selected = null; game.announce("옮길 곳이 없어 선택을 풀었습니다."); }
    } else if (selected && canMove(selected, pile)) move(selected, pile);
    else if (pileCards(pile).length) {
      selected = here;
      hinted = null;
      game.announce(nameOf(cardsFrom(here)[0]) + " 카드를 골랐습니다.");
    } else selected = null;
    render();
  }

  let drag = null, dragged = false;
  board.addEventListener("pointerdown", event => {
    dragged = false;
    const element = event.target.closest(".is-movable");
    if (!element || !event.isPrimary || event.button !== 0 || finished) return;
    const [pile, position] = element.dataset.key.split(":");
    drag = { from: { pile: pile, index: Number(position) }, x: event.clientX, y: event.clientY, id: event.pointerId, ghost: null,
      key: element.dataset.key, slack: DRAG_START[event.pointerType] || DRAG_START.touch };
  });
  function startDrag() {
    stopAuto();
    drag.selected = selected;
    selected = null;
    hinted = null;
    // Only classes change here: redrawing would remove the card under the finger
    // and some browsers then stop sending its pointer events.
    board.querySelectorAll(".is-selected, .is-hinted, .is-target").forEach(item =>
      item.classList.remove("is-selected", "is-hinted", "is-target"));
    const { pile, index } = drag.from;
    const cards = Array.from(board.querySelectorAll('[data-pile="' + pile + '"] .is-movable')).slice(index);
    const rect = cards[0].getBoundingClientRect();
    const ghost = document.createElement("div");
    ghost.className = "sol-ghost";
    ghost.setAttribute("aria-hidden", "true");
    ghost.style.cssText = "left:" + rect.left + "px;top:" + rect.top + "px;width:" + rect.width + "px";
    cards.forEach(card => {
      const copy = card.cloneNode(true);
      copy.tabIndex = -1;
      ghost.appendChild(copy);
      card.classList.add("is-dragging");
    });
    board.appendChild(ghost);
    PILES.filter(to => canMove(drag.from, to)).forEach(to =>
      last(board.querySelectorAll('[data-pile="' + to + '"] button')).classList.add("is-target"));
    drag.ghost = ghost;
  }
  // The legal pile the dragged card covers most, if any.
  function dropTarget() {
    const card = drag.ghost.firstChild.getBoundingClientRect();
    let found = null, most = 0;
    PILES.filter(pile => canMove(drag.from, pile)).forEach(pile => {
      const rect = board.querySelector('[data-pile="' + pile + '"]').getBoundingClientRect();
      const width = Math.min(card.right, rect.right) - Math.max(card.left, rect.left);
      const height = Math.min(card.bottom, rect.bottom) - Math.max(card.top, rect.top);
      if (width > 0 && height > 0 && width * height > most) { most = width * height; found = pile; }
    });
    return found;
  }
  window.addEventListener("pointermove", event => {
    if (!drag || event.pointerId !== drag.id) return;
    const x = event.clientX - drag.x, y = event.clientY - drag.y;
    if (!drag.ghost) {
      if (Math.hypot(x, y) < drag.slack) return;
      dragged = true;
      startDrag();
    }
    drag.ghost.style.transform = "translate(" + x + "px," + y + "px)";
  });
  function endDrag(event, dropped) {
    if (!drag || event.pointerId !== drag.id) return;
    if (drag.ghost) {
      const rects = new Map();
      drag.ghost.querySelectorAll("[data-card]").forEach(card => rects.set(card.dataset.card, card.getBoundingClientRect()));
      const to = dropped && dropTarget();
      const { from, key, selected: before } = drag;
      const slipped = dropped && !to && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < TAP_SLIP;
      drag.ghost.remove();
      if (slipped) { selected = before; press(key); }
      else {
        if (to) move(from, to);
        render(rects);
      }
    }
    drag = null;
  }
  window.addEventListener("pointerup", event => endDrag(event, true));
  window.addEventListener("pointercancel", event => endDrag(event, false));

  board.addEventListener("click", event => {
    // A drag may end with a click of its own; keyboard clicks have detail 0.
    if (dragged && event.detail) { dragged = false; return; }
    const element = event.target.closest("button");
    if (element) press(element.dataset.key);
    else {
      const pile = event.target.closest(".sol-pile");
      if (pile && selected && canMove(selected, pile.dataset.pile)) press(pile.dataset.pile + ":0");
    }
  });

  function neighborKey(key, arrow) {
    const [pile, position] = key.split(":");
    const lastKey = name => name === "stock" ? "stock" : name + ":" + Math.max(0, pileCards(name).length - 1);
    const top = Object.keys(TOP_COLUMNS);
    if (pile[0] === "t") {
      const column = Number(pile[1]), index = Number(position);
      if (arrow === "ArrowLeft") return column ? lastKey("t" + (column - 1)) : null;
      if (arrow === "ArrowRight") return column < 6 ? lastKey("t" + (column + 1)) : null;
      if (arrow === "ArrowDown") return index + 1 < pileCards(pile).length ? pile + ":" + (index + 1) : null;
      if (index) return pile + ":" + (index - 1);
      return lastKey(top.filter(name => TOP_COLUMNS[name] <= column).pop());
    }
    const place = top.indexOf(pile);
    if (arrow === "ArrowLeft") return place ? lastKey(top[place - 1]) : null;
    if (arrow === "ArrowRight") return place < top.length - 1 ? lastKey(top[place + 1]) : null;
    return arrow === "ArrowDown" ? "t" + TOP_COLUMNS[pile] + ":0" : null;
  }
  board.addEventListener("keydown", event => {
    const element = event.target.closest("button");
    if (!element || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === "Escape" && selected) { selected = null; render(); return; }
    if (!event.key.startsWith("Arrow")) return;
    event.preventDefault();
    const key = neighborKey(element.dataset.key, event.key);
    const next = key && board.querySelector('[data-key="' + key + '"]');
    if (!next) return;
    element.tabIndex = -1;
    next.tabIndex = 0;
    focusKey = key;
    next.focus();
  });
  document.addEventListener("keydown", event => {
    if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === "z" && !game.isTyping(event.target)) {
      event.preventDefault();
      undo();
    }
  });

  function restart() {
    stopAuto();
    state = deal();
    history = []; selected = null; hinted = null; finished = false; counted = false; focusKey = "stock";
    clock.stop(); clock.set(0);
    game.result("");
    render();
  }
  function restore() {
    const saved = game.read(SAVE_KEY, null);
    if (!saved || !saved.state) return false;
    const { stock, waste, foundations, tableau } = saved.state;
    if (![stock, waste, foundations, tableau, saved.history].every(Array.isArray)) return false;
    const all = [stock, waste, ...foundations, ...tableau.flatMap(column => [column.down, column.up])].flat();
    if (new Set(all).size !== 52) return false;
    draw = saved.draw === 3 ? 3 : 1;
    picker.set(String(draw));
    state = saved.state;
    history = saved.history;
    counted = true;
    clock.set(Number(saved.seconds) || 0);
    game.result("하던 게임을 이어서 합니다.");
    render();
    return true;
  }

  $("restart-solitaire").addEventListener("click", restart);
  $("undo-solitaire").addEventListener("click", undo);
  $("hint-solitaire").addEventListener("click", showHint);
  $("auto-solitaire").addEventListener("click", autoFinish);
  const picker = game.choice($("solitaire-draw"), String(draw), value => {
    draw = Number(value);
    game.write(DRAW_KEY, draw);
    restart();
  });
  document.addEventListener("visibilitychange", () => { if (document.hidden) save(); });
  window.addEventListener("pagehide", save);

  if (!restore()) restart();
})();
