// Shared by the puzzle arcade pages: storage, clock, result line, sharing, keyboard grid.
window.ArcadeGame = (function () {
  "use strict";

  // localStorage throws when the browser blocks it; games must still run then.
  function read(key, fallback) {
    try {
      const raw = localStorage.getItem(key);
      return raw === null ? fallback : JSON.parse(raw);
    } catch (error) {
      return fallback;
    }
  }
  function write(key, value) {
    try { localStorage.setItem(key, JSON.stringify(value)); } catch (error) { /* not saved */ }
  }
  function remove(key) {
    try { localStorage.removeItem(key); } catch (error) { /* nothing to remove */ }
  }

  function shuffle(list) {
    for (let i = list.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [list[i], list[j]] = [list[j], list[i]];
    }
    return list;
  }

  function formatTime(seconds) {
    const minutes = Math.floor(seconds / 60);
    return minutes + ":" + String(seconds % 60).padStart(2, "0");
  }
  function speakTime(seconds) {
    const minutes = Math.floor(seconds / 60);
    return (minutes ? minutes + "분 " : "") + (seconds % 60) + "초";
  }

  // Counts whole seconds while running and while the page is visible.
  function clock(element) {
    let seconds = 0, timer = null, running = false;
    function show() { element.textContent = formatTime(seconds); }
    function sync() {
      clearInterval(timer);
      timer = running && !document.hidden ? setInterval(() => { seconds++; show(); }, 1000) : null;
    }
    document.addEventListener("visibilitychange", sync);
    return {
      start() { if (!running) { running = true; sync(); } },
      stop() { running = false; sync(); },
      set(value) { seconds = value; show(); },
      get seconds() { return seconds; }
    };
  }

  function track(tool, action) {
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: tool, action: action });
  }

  const resultBox = document.getElementById("game-result");
  const liveBox = document.getElementById("game-live");

  // Text for screen readers only, e.g. what a move did.
  function announce(text) { liveBox.textContent = text; }

  function share(tool, text) {
    const url = location.origin + location.pathname;
    if (navigator.share) {
      navigator.share({ text: text, url: url }).then(() => track(tool, "share")).catch(() => {});
      return;
    }
    const done = message => { resultBox.querySelector("span").textContent = message; };
    if (!navigator.clipboard) { done(text + " " + url); return; }
    navigator.clipboard.writeText(text + " " + url)
      .then(() => { done("기록과 주소를 복사했습니다."); track(tool, "share"); })
      .catch(() => done(text + " " + url));
  }

  // The line above the board. options.share = {tool, text} adds a share button.
  function result(text, options) {
    resultBox.textContent = "";
    if (!text) return;
    const message = document.createElement("span");
    message.textContent = text;
    resultBox.appendChild(message);
    if (options && options.share) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = "공유";
      button.addEventListener("click", () => share(options.share.tool, options.share.text));
      resultBox.appendChild(button);
    }
  }

  // Arrow keys move between the buttons of a grid; only one of them is a tab stop.
  function gridKeys(container, columns) {
    const step = { ArrowLeft: [0, -1], ArrowRight: [0, 1], ArrowUp: [-1, 0], ArrowDown: [1, 0] };
    container.addEventListener("keydown", event => {
      const delta = step[event.key];
      if (!delta || event.ctrlKey || event.altKey || event.metaKey) return;
      const items = Array.from(container.querySelectorAll("button"));
      const index = items.indexOf(event.target);
      if (index < 0) return;
      event.preventDefault();
      const width = columns();
      const row = Math.floor(index / width) + delta[0], column = index % width + delta[1];
      const next = items[row * width + column];
      if (column >= 0 && column < width && row >= 0 && next) next.focus();
    });
    container.addEventListener("focusin", event => {
      if (event.target.tagName !== "BUTTON") return;
      container.querySelectorAll('button[tabindex="0"]').forEach(item => { item.tabIndex = -1; });
      event.target.tabIndex = 0;
    });
  }

  // A row of buttons where one is pressed, for levels and modes.
  function choice(container, value, onChange) {
    const buttons = Array.from(container.querySelectorAll("button"));
    function set(next) {
      buttons.forEach(button => button.setAttribute("aria-pressed", String(button.value === next)));
    }
    buttons.forEach(button => button.addEventListener("click", () => {
      set(button.value);
      onChange(button.value);
    }));
    set(value);
    return { set: set };
  }

  function isTyping(target) {
    return target instanceof Element && target.closest("input, textarea, select, [contenteditable]") !== null;
  }

  const calm = window.matchMedia("(prefers-reduced-motion: reduce)");

  return {
    read, write, remove, shuffle, formatTime, speakTime, clock, track, announce, result, gridKeys, choice, isTyping,
    get reducedMotion() { return calm.matches; }
  };
})();
