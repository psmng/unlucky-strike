(function () {
  "use strict";

  // Deposit/savings comparison: re-rank rows for the chosen term and group and
  // recompute after-tax interest for the entered amount. Rows carry
  // data-rates = [[term, maxRate, compound, baseRate], ...].
  var box = document.getElementById("pr-calc");
  var table = document.getElementById("pr-table");
  if (!box || !table) return;
  var installment = box.getAttribute("data-installment") === "true";
  var tax = Number(box.getAttribute("data-tax")) || 0.154;
  var amount = document.getElementById("pr-amount");
  var term = document.getElementById("pr-term");
  var group = document.getElementById("pr-group");
  var termLabel = document.getElementById("pr-term-label");
  var count = document.getElementById("pr-count");
  var body = table.tBodies[0];
  var rows = Array.prototype.slice.call(body.rows).map(function (tr) {
    var rates = {};
    JSON.parse(tr.getAttribute("data-rates") || "[]").forEach(function (r) {
      rates[r[0]] = { max: r[1], compound: r[2], base: r[3] };
    });
    return { tr: tr, rates: rates, group: tr.getAttribute("data-group") };
  });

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

  function render() {
    var months = Number(term.value);
    var money = Number(amount.value) || 0;
    var g = group.value;
    var shown = rows.filter(function (row) {
      var visible = !!row.rates[months] && (!g || row.group === g);
      row.tr.hidden = !visible;
      return visible;
    });
    shown.sort(function (a, b) {
      return b.rates[months].max - a.rates[months].max || (b.rates[months].base || 0) - (a.rates[months].base || 0);
    });
    shown.forEach(function (row, i) {
      var r = row.rates[months];
      var net = Math.floor(interest(money, r.max, months, r.compound) * (1 - tax));
      row.tr.querySelector(".pr-rank").textContent = String(i + 1);
      row.tr.querySelector(".pr-base").textContent = pct(r.base);
      row.tr.querySelector(".pr-max").innerHTML = "<strong>" + pct(r.max) + "</strong>";
      row.tr.querySelector(".pr-interest").textContent = money > 0 ? net.toLocaleString("ko-KR") + "원" : "-";
      body.appendChild(row.tr);
    });
    rows.forEach(function (row) {
      if (row.tr.hidden) body.appendChild(row.tr);
    });
    termLabel.textContent = months + "개월";
    count.textContent = shown.length + "개 상품";
  }

  [amount, term, group].forEach(function (el) {
    el.addEventListener("input", render);
    el.addEventListener("change", render);
  });
  render();
})();
