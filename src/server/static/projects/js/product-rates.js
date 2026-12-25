(function () {
  "use strict";

  // Deposit/savings comparison: re-rank the bank and savings bank tables for
  // the chosen term and basis (base or preferential rate) and recompute
  // after-tax interest for the entered amount. Rows carry
  // data-rates = [[term, maxRate, compound, baseRate], ...]; a term has a
  // second entry when another option has a higher preferential rate. Rows with
  // data-limit take no more than that, so the interest stops there too.
  var box = document.getElementById("pr-calc");
  if (!box) return;
  var installment = box.getAttribute("data-installment") === "true";
  var tax = Number(box.getAttribute("data-tax")) || 0.154;
  var amount = document.getElementById("pr-amount");
  var term = document.getElementById("pr-term");
  var sort = document.getElementById("pr-sort");
  var SHORT_ROWS = 10; // .pr-short in finance-dashboard.css

  function value(rate, key) {
    return rate[key] == null ? 0 : rate[key];
  }

  // Order for a basis: that rate first, the other one breaks ties.
  function compare(a, b, basis) {
    var other = basis === "base" ? "max" : "base";
    return value(b, basis) - value(a, basis) || value(b, other) - value(a, other);
  }

  var lists = Array.prototype.map.call(document.querySelectorAll(".pr-list"), function (section) {
    var table = section.querySelector(".pr-table");
    var list = {
      section: section,
      table: table,
      body: table.tBodies[0],
      button: section.querySelector(".pr-all"),
      label: section.querySelector(".pr-all").textContent.trim().split(" ")[0],
      shown: 0,
      rows: Array.prototype.map.call(table.tBodies[0].rows, function (tr) {
        var rates = JSON.parse(tr.getAttribute("data-rates") || "[]").map(function (r) {
          return { term: r[0], max: r[1], compound: r[2], base: r[3] };
        });
        return {
          tr: tr,
          rates: rates,
          limit: Number(tr.getAttribute("data-limit")) || Infinity,
          limitText: tr.getAttribute("data-limit-text")
        };
      })
    };
    list.button.addEventListener("click", function () {
      table.classList.toggle("pr-short");
      renderButton(list);
      if (table.classList.contains("pr-short")) section.scrollIntoView();
    });
    return list;
  });

  function renderButton(list) {
    var short = list.table.classList.contains("pr-short");
    list.button.hidden = list.shown <= SHORT_ROWS;
    list.button.setAttribute("aria-expanded", String(!short));
    list.button.textContent = short ? list.label + " 전체 " + list.shown + "개 보기" : list.label + " " + SHORT_ROWS + "위까지만 보기";
  }

  function pct(v) {
    return v == null ? "-" : v.toFixed(2) + "%";
  }

  function interest(principal, rate, months, compound) {
    var r = rate / 100;
    var m = r / 12;
    var total = 0;
    if (!installment) {
      return compound ? principal * (Math.pow(1 + m, months) - 1) : principal * r * months / 12;
    }
    if (!compound) return principal * m * months * (months + 1) / 2;
    for (var k = 1; k <= months; k++) total += principal * (Math.pow(1 + m, k) - 1);
    return total;
  }

  function cell(tr, name, text, strong) {
    var td = tr.querySelector(name);
    var el = strong ? document.createElement("strong") : null;
    if (el) el.textContent = text;
    td.replaceChildren(el || text);
  }

  function renderList(list, months, money, basis) {
    var shown = [];
    list.rows.forEach(function (row) {
      row.rate = row.rates.filter(function (r) { return r.term === months; }).sort(function (a, b) {
        return compare(a, b, basis);
      })[0];
      row.tr.hidden = !row.rate;
      if (row.rate) shown.push(row);
    });
    shown.sort(function (a, b) { return compare(a.rate, b.rate, basis); });
    shown.forEach(function (row, i) {
      var r = row.rate;
      var paid = Math.min(money, row.limit);
      var net = paid > 0 && r[basis] != null ? Math.floor(interest(paid, r[basis], months, r.compound) * (1 - tax)) : null;
      cell(row.tr, ".pr-rank", String(i + 1));
      cell(row.tr, ".pr-base", pct(r.base), basis === "base");
      cell(row.tr, ".pr-max", pct(r.max), basis === "max");
      cell(row.tr, ".pr-interest", net == null ? "-" : net.toLocaleString("ko-KR") + "원");
      if (net != null && paid < money) {
        var note = document.createElement("small");
        note.className = "pr-capped";
        note.textContent = (installment ? "월 " : "") + row.limitText + " 기준";
        row.tr.querySelector(".pr-interest").appendChild(note);
      }
      list.body.appendChild(row.tr);
    });
    list.rows.forEach(function (row) {
      if (!row.rate) list.body.appendChild(row.tr);
    });
    list.shown = shown.length;
    list.section.querySelector(".pr-term-label").textContent = months + "개월";
    list.section.querySelector(".pr-basis").textContent = basis === "base" ? "기본금리" : "최고금리";
    list.section.querySelector(".pr-count").textContent = shown.length + "개 상품";
    renderButton(list);
  }

  function render() {
    var months = Number(term.value);
    var money = Number(amount.value) || 0;
    lists.forEach(function (list) { renderList(list, months, money, sort.value); });
  }

  [amount, term, sort].forEach(function (el) {
    el.addEventListener("input", render);
  });
  render();
})();
