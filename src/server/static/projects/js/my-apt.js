(function () {
  "use strict";
  // 내 관심 아파트. The saved complexes and the last visit are kept in this
  // browser only (localStorage). Prices come from the server as HTML list
  // items for the saved ids, sent by POST so they stay out of the URL. Also
  // runs the save button on 아파트 단지 pages, where there is no list.
  var KEY = "us-my-apt";
  var MAX = 30;
  var NEWS_OPEN = 5;
  var ROWS_OPEN = 10;
  var app = document.getElementById("aw-app");
  var memory = null; // Used when the browser refuses to store.
  var blocked = false;

  function each(list, fn) { Array.prototype.forEach.call(list, fn); }
  function byId(id) { return document.getElementById(id); }

  // {items: [{id, n: name, a: chosen area}], cur: {day, at}, prev: {day, at}}
  // day: newest data day seen on a visit, at: the date of that visit.
  function read() {
    var state = memory;
    try { state = JSON.parse(localStorage.getItem(KEY)) || state; } catch (error) { /* stays in memory */ }
    if (!state || !Array.isArray(state.items)) state = { items: [] };
    state.items = state.items.filter(function (item) { return item && item.id > 0; });
    return state;
  }
  function write(state) {
    memory = state;
    try { localStorage.setItem(KEY, JSON.stringify(state)); } catch (error) { blocked = true; }
  }
  function find(state, id) {
    return state.items.filter(function (item) { return item.id === id; })[0];
  }
  function track(action) {
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "my-apt", action: action });
  }

  // Every save button on the page shows whether its complex is saved.
  function paintButtons(root) {
    var state = read();
    each((root || document).querySelectorAll("button[data-apt]"), function (button) {
      var on = !!find(state, Number(button.getAttribute("data-apt")));
      button.setAttribute("aria-pressed", on ? "true" : "false");
      if (button.hasAttribute("data-on")) button.textContent = button.getAttribute(on ? "data-on" : "data-off");
    });
  }

  document.addEventListener("click", function (event) {
    var button = event.target.closest ? event.target.closest("button[data-apt]") : null;
    if (!button) return;
    var id = Number(button.getAttribute("data-apt"));
    var name = button.getAttribute("data-name") || "";
    var state = read();
    var saved = find(state, id);
    if (!saved && state.items.length >= MAX) {
      say("관심 단지는 최대 " + MAX + "곳까지 저장할 수 있습니다. 보지 않는 단지를 먼저 해제해 주세요.");
      return;
    }
    if (saved) state.items = state.items.filter(function (item) { return item.id !== id; });
    else state.items.push({ id: id, n: name });
    write(state);
    paintButtons();
    track(saved ? "remove" : "save");
    if (app) {
      if (saved) dropItem(id, saved); else addItem(id);
    }
    say(blocked ? "이 브라우저가 저장을 막고 있어 페이지를 닫으면 목록이 사라집니다."
      : saved ? name + " 저장을 해제했습니다." : name + " 단지를 저장했습니다.", saved ? saved : null);
  });

  // A short message at the bottom of the screen, with 되돌리기 after a removal.
  var toast = null;
  var toastTimer = 0;
  function say(text, undo) {
    if (!toast) {
      toast = document.createElement("div");
      toast.className = "aw-toast";
      toast.setAttribute("role", "status");
      document.body.appendChild(toast);
    }
    toast.textContent = text;
    if (undo) {
      var button = document.createElement("button");
      button.type = "button";
      button.textContent = "되돌리기";
      button.addEventListener("click", function () {
        var state = read();
        if (!find(state, undo.id)) state.items.push(undo);
        write(state);
        paintButtons();
        if (app) addItem(undo.id);
        toast.hidden = true;
      });
      toast.appendChild(button);
    }
    toast.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { toast.hidden = true; }, undo ? 8000 : 4000);
  }

  paintButtons();
  window.addEventListener("storage", function (event) {
    if (event.key !== KEY) return;
    paintButtons();
    if (app) loadAll();
  });
  if (!app) return;

  // ---------------------------------------------------------------- saved list
  var list = byId("aw-list");
  var news = byId("aw-news");
  var asof = app.getAttribute("data-asof");

  function post(field, value) {
    return fetch(app.getAttribute("data-api"), {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: field + "=" + encodeURIComponent(value)
    }).then(function (response) {
      if (!response.ok) throw new Error("HTTP " + response.status);
      return response.text();
    });
  }

  // A visit counts once per data day, so a reload keeps showing the same news.
  function noteVisit() {
    if (!asof) return;
    var state = read();
    if (state.cur && state.cur.day === asof) return;
    if (state.cur) state.prev = state.cur;
    var now = new Date();
    state.cur = { day: asof, at: (now.getMonth() + 1) + "월 " + now.getDate() + "일" };
    write(state);
  }

  function frame() {
    var count = read().items.length;
    byId("aw-count").textContent = count ? count + "곳 저장" : "";
    byId("aw-intro").hidden = count > 0;
    byId("aw-find-label").textContent = count ? "단지 추가" : "단지 찾기";
    if (byId("aw-pop")) byId("aw-pop").hidden = count > 0;
    list.hidden = count === 0;
    if (!count) news.hidden = true;
  }

  function waiting(item) {
    var li = document.createElement("li");
    li.className = "aw-wait";
    li.setAttribute("data-saved", item.id);
    li.textContent = (item.n || "단지") + " 불러오는 중";
    return li;
  }
  function itemOf(id) { return list.querySelector('li[data-saved="' + id + '"]'); }

  function showArea(li, key) {
    each(li.querySelectorAll(".aw-area"), function (area) { area.hidden = area.getAttribute("data-area") !== key; });
  }

  // Choose the area and the new deals of an item that came from the server.
  function prepare(li, state) {
    var item = find(state, Number(li.getAttribute("data-saved"))) || {};
    var select = li.querySelector("select");
    if (select) {
      var keys = Array.prototype.map.call(select.options, function (o) { return o.value; });
      var main = li.getAttribute("data-main");
      var key = keys.indexOf(String(item.a)) >= 0 ? String(item.a) : keys.indexOf(main) >= 0 ? main : keys[0];
      select.value = key;
      showArea(li, key);
    }
    var since = state.prev && state.prev.day;
    var shown = 0;
    each(li.querySelectorAll(".aw-new li"), function (deal) {
      var seen = deal.getAttribute("data-seen");
      // First visit: the deals of the newest day.
      var isNew = !!asof && (since ? seen > since : seen >= asof);
      if (isNew) shown += 1;
      deal.hidden = !isNew || shown > NEWS_OPEN;
    });
    li.setAttribute("data-new", shown);
    if (shown) li.querySelector(".aw-new").hidden = false;
    if (shown > NEWS_OPEN) {
      var rest = document.createElement("li");
      rest.className = "muted";
      rest.textContent = "그 밖에 " + (shown - NEWS_OPEN) + "건은 단지 페이지에서 볼 수 있습니다.";
      li.querySelector(".aw-new").appendChild(rest);
    }
  }

  function countNews() {
    var state = read();
    var deals = 0;
    var places = 0;
    each(list.children, function (li) {
      var n = Number(li.getAttribute("data-new")) || 0;
      deals += n;
      if (n) places += 1;
    });
    news.hidden = !asof || !list.children.length || !!list.querySelector(".aw-wait");
    if (news.hidden) return;
    var day = asof.split("-");
    news.textContent = state.prev ? "지난번 방문(" + state.prev.at + ") 뒤 " : Number(day[1]) + "월 " + Number(day[2]) + "일 자료에 ";
    var main = document.createElement("strong");
    main.textContent = deals ? places + "개 단지의 새 거래 " + deals + "건이 올라왔습니다." : "저장한 단지의 새 거래가 없습니다.";
    news.appendChild(main);
  }

  // Put the server's answer in place of the waiting items.
  function load(ids) {
    return post("ids", ids.join(",")).then(function (html) {
      var box = document.createElement("ul");
      box.innerHTML = html;
      var state = read();
      each(Array.prototype.slice.call(box.children), function (li) {
        var old = itemOf(li.getAttribute("data-saved"));
        if (!old) return; // Removed while loading.
        prepare(li, state);
        list.replaceChild(li, old);
      });
      each(list.querySelectorAll(".aw-wait"), function (li) {
        if (ids.indexOf(Number(li.getAttribute("data-saved"))) >= 0) fail(li, "단지 정보를 찾지 못했습니다.");
      });
      paintButtons(list);
      countNews();
    }).catch(function () {
      each(list.querySelectorAll(".aw-wait"), function (li) { fail(li, "가격을 불러오지 못했습니다. 잠시 뒤 새로고침해 주세요."); });
    });
  }
  function fail(li, text) {
    var item = find(read(), Number(li.getAttribute("data-saved"))) || {};
    li.className = "aw-failed";
    li.textContent = (item.n || "단지") + ": " + text;
  }

  function loadAll() {
    var state = read();
    list.textContent = "";
    state.items.forEach(function (item) { list.appendChild(waiting(item)); });
    frame();
    if (!state.items.length) return;
    load(state.items.map(function (item) { return item.id; })).then(function () {
      // Complexes with new deals first, otherwise in the order saved.
      each(Array.prototype.slice.call(list.children), function (li) { if (!Number(li.getAttribute("data-new"))) list.appendChild(li); });
    });
  }
  function addItem(id) {
    if (itemOf(id)) return;
    list.appendChild(waiting(find(read(), id)));
    frame();
    load([id]);
  }
  function dropItem(id) {
    var li = itemOf(id);
    if (li) list.removeChild(li);
    frame();
    countNews();
  }

  list.addEventListener("change", function (event) {
    var li = event.target.closest("li[data-saved]");
    if (!li || event.target.tagName !== "SELECT") return;
    showArea(li, event.target.value);
    var state = read();
    var item = find(state, Number(li.getAttribute("data-saved")));
    if (item) { item.a = Number(event.target.value); write(state); }
  });

  // ---------------------------------------------------------------- search
  var input = byId("aw-q");
  var hits = byId("aw-hits");
  var typing = 0;
  var asked = 0;
  input.addEventListener("input", function () {
    clearTimeout(typing);
    var q = input.value.trim();
    asked += 1;
    if (q.length < 2) { hits.hidden = true; return; }
    typing = setTimeout(function () {
      var mine = asked;
      post("q", q).then(function (html) {
        if (mine !== asked) return; // A newer search is under way.
        hits.innerHTML = html;
        paintButtons(hits);
        hits.hidden = false;
      }).catch(function () {
        if (mine === asked) hits.hidden = true;
      });
    }, 250);
  });
  input.addEventListener("keydown", function (event) {
    if (event.key === "Escape") { input.value = ""; hits.hidden = true; asked += 1; }
  });

  // ---------------------------------------------------------------- new deals
  var tabs = byId("aw-tabs");
  if (tabs) {
    var more = byId("aw-more");
    var rows = byId("aw-rows").tBodies[0].rows;
    var showRows = function (tab, all) {
      var shown = 0;
      each(rows, function (row) {
        var inTab = row.getAttribute("data-tabs").split(" ").indexOf(tab) >= 0;
        if (inTab) shown += 1;
        row.hidden = !inTab || (!all && shown > ROWS_OPEN);
      });
      more.hidden = all || shown <= ROWS_OPEN;
      more.setAttribute("data-for", tab);
    };
    more.setAttribute("data-for", "0");
    tabs.addEventListener("click", function (event) {
      var button = event.target.closest("button[data-tab]");
      if (!button) return;
      each(tabs.children, function (b) { b.setAttribute("aria-pressed", b === button ? "true" : "false"); });
      showRows(button.getAttribute("data-tab"), false);
      track("region");
    });
    more.addEventListener("click", function () {
      showRows(more.getAttribute("data-for"), true);
      track("more");
    });
  }

  noteVisit();
  loadAll();
})();
