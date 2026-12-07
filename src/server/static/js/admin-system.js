// /admin/system/: refresh the live tiles every 5 seconds while the tab is
// visible, and draw the last 5 minutes of CPU use and temperature.
(function () {
  "use strict";

  var URL = "/admin/system/live/";
  var EVERY = 5000;
  var KEEP = 60;
  var LEVELS = ["sm-ok", "sm-warn", "sm-error", "sm-unknown"];
  var previous = null;
  var history = { cpu: [], temp: [] };
  var timer = null;
  var paused = false;
  var pauseButton = document.querySelector(".sm-pause");

  function set(key, text, level) {
    document.querySelectorAll('[data-live="' + key + '"]').forEach(function (el) {
      el.textContent = text;
      if (level) {
        LEVELS.forEach(function (c) { el.classList.remove(c); });
        el.classList.add("sm-" + level);
      }
    });
  }

  function cpuLevel(v) { return v >= 90 ? "error" : v >= 70 ? "warn" : "ok"; }

  function push(name, value) {
    var list = history[name];
    list.push(value);
    if (list.length > KEEP) { list.shift(); }
    var line = document.querySelector('[data-spark="' + name + '"]');
    if (!line) { return; }
    var step = 720 / (KEEP - 1);
    var offset = KEEP - list.length;
    line.setAttribute("points", list.map(function (v, i) {
      if (v === null) { v = 0; }
      var y = 100 - Math.max(0, Math.min(100, v));
      return ((offset + i) * step).toFixed(1) + "," + y.toFixed(1);
    }).join(" "));
  }

  function apply(d) {
    var cpu = null;
    if (previous && d.cpu_total !== null && d.cpu_total > previous.cpu_total) {
      var total = d.cpu_total - previous.cpu_total;
      var idle = d.cpu_idle - previous.cpu_idle;
      cpu = Math.round((total - idle) / total * 100);
      set("cpu", cpu + "%", cpuLevel(cpu));
    }
    previous = d;
    set("time", d.time);
    if (d.freq) { set("freq", d.freq); }
    if (d.temp !== null) { set("temp", d.temp + "°C", d.temp_level); }
    if (d.load) { set("load", d.load, d.load_level); }
    if (d.tasks) { set("tasks", d.tasks); }
    if (d.mem_percent !== null) { set("mem_percent", d.mem_percent + "%", d.mem_level); }
    if (d.mem) { set("mem", d.mem); }
    if (d.swap) { set("swap", d.swap); }
    if (d.uptime) { set("uptime", d.uptime); }
    if (cpu !== null) { push("cpu", cpu); }
    if (d.temp !== null) { push("temp", d.temp); }
  }

  function tick() {
    if (paused || document.hidden) { return; }
    fetch(URL, { credentials: "same-origin", cache: "no-store" })
      .then(function (r) {
        if (r.redirected || !r.ok) { throw new Error("status " + r.status); }
        return r.json();
      })
      .then(apply)
      .catch(function () { set("time", "연결 끊김"); });
  }

  function start() {
    if (timer) { return; }
    tick();
    timer = setInterval(tick, EVERY);
  }

  function stop() {
    clearInterval(timer);
    timer = null;
  }

  if (pauseButton) {
    pauseButton.addEventListener("click", function () {
      paused = !paused;
      pauseButton.setAttribute("aria-pressed", String(paused));
      pauseButton.textContent = paused ? "자동 갱신 다시 시작" : "자동 갱신 멈춤";
      if (paused) { stop(); } else { start(); }
    });
  }
  document.addEventListener("visibilitychange", function () {
    if (document.hidden) { stop(); } else if (!paused) { start(); }
  });
  start();
})();
