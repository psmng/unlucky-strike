(function () {
  "use strict";
  const board = document.getElementById("board-memory");
  const result = document.getElementById("game-result");
  const symbols = ["★","●","▲","◆","☀","☾","♥","✚"];
  let cards = [], open = [], matched = new Set(), moves = 0, locked = false;
  let best = Number(localStorage.getItem("arcade-memory-best") || 0);
  document.getElementById("memory-best").textContent = best || "-";

  function restart() {
    cards = [...symbols, ...symbols].sort(() => Math.random() - 0.5);
    open = []; matched = new Set(); moves = 0; locked = false;
    document.getElementById("memory-moves").textContent = "0";
    result.textContent = "";
    render();
  }
  function render() {
    board.innerHTML = "";
    cards.forEach((symbol, index) => {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "memory-card";
      card.textContent = symbol;
      if (!matched.has(index) && !open.includes(index)) card.classList.add("is-hidden");
      if (matched.has(index)) card.classList.add("is-matched");
      card.addEventListener("click", () => flip(index));
      board.appendChild(card);
    });
  }
  function flip(index) {
    if (locked || matched.has(index) || open.includes(index)) return;
    open.push(index);
    render();
    if (open.length !== 2) return;
    moves++;
    document.getElementById("memory-moves").textContent = moves;
    const [a,b] = open;
    if (cards[a] === cards[b]) {
      matched.add(a); matched.add(b); open = [];
      if (matched.size === cards.length) {
        if (!best || moves < best) {
          best = moves;
          localStorage.setItem("arcade-memory-best", best);
          document.getElementById("memory-best").textContent = best;
        }
        result.textContent = "모두 완성했습니다! " + moves + "번 이동";
      }
      render();
    } else {
      locked = true;
      setTimeout(() => { open = []; locked = false; render(); }, 650);
    }
  }
  document.getElementById("restart-memory").addEventListener("click", restart);
  restart();
})();
