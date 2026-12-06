(function () {
  "use strict";

  // Chart period tabs, each set switching the panels of its own section.
  document.querySelectorAll("[data-chart]").forEach(function (button) {
    button.addEventListener("click", function () {
      var key = button.getAttribute("data-chart");
      var scope = button.closest("section") || document;
      scope.querySelectorAll("[data-chart]").forEach(function (b) {
        b.setAttribute("aria-pressed", String(b === button));
      });
      scope.querySelectorAll("[data-chart-panel]").forEach(function (panel) {
        panel.hidden = panel.getAttribute("data-chart-panel") !== key;
      });
    });
  });

  // Converter: amount in the chosen currency <-> won, at the published rate.
  var dataNode = document.getElementById("fx-data");
  var amount = document.getElementById("fx-amount");
  var select = document.getElementById("fx-from");
  var swap = document.getElementById("fx-swap");
  var result = document.getElementById("fx-result");
  if (!dataNode || !amount || !select || !result) return;

  var rates = {};
  JSON.parse(dataNode.textContent).forEach(function (c) { rates[c.slug] = c; });
  var toWon = true;

  function format(value, decimals) {
    return value.toLocaleString("ko-KR", { minimumFractionDigits: decimals, maximumFractionDigits: decimals });
  }

  function render() {
    var c = rates[select.value];
    var value = Number(amount.value);
    if (!c || !isFinite(value) || amount.value === "") {
      result.textContent = "";
      return;
    }
    var perUnit = c.value / c.unit;
    if (toWon) {
      var won = value * perUnit;
      result.textContent = format(value, value % 1 ? 2 : 0) + " " + c.code + " = " + format(won, won < 100 ? 2 : 0) + "원";
    } else {
      result.textContent = format(value, 0) + "원 = " + format(value / perUnit, c.decimals) + " " + c.code;
    }
  }

  amount.addEventListener("input", render);
  select.addEventListener("change", render);
  if (swap) {
    swap.addEventListener("click", function () {
      var c = rates[select.value];
      var value = Number(amount.value) || 0;
      if (c) {
        var perUnit = c.value / c.unit;
        amount.value = toWon ? Math.round(value * perUnit) : Number((value / perUnit).toFixed(c.decimals));
      }
      toWon = !toWon;
      render();
    });
  }
  render();
})();

(function () {
  "use strict";

  // Cash exchange fee: base rate +/- spread x (1 - preference).
  var box = document.getElementById("fx-fee");
  if (!box) return;
  var rate = Number(box.getAttribute("data-rate"));
  var unit = Number(box.getAttribute("data-unit")) || 1;
  var amount = document.getElementById("fee-amount");
  var side = document.getElementById("fee-side");
  var spread = document.getElementById("fee-spread");
  var pref = document.getElementById("fee-pref");
  var out = {
    rate: document.getElementById("fee-rate"),
    total: document.getElementById("fee-total"),
    totalLabel: document.getElementById("fee-total-label"),
    base: document.getElementById("fee-base"),
    cost: document.getElementById("fee-cost")
  };

  function won(value) {
    var digits = Math.abs(value) < 100 ? 2 : 0;
    return value.toLocaleString("ko-KR", { minimumFractionDigits: digits, maximumFractionDigits: digits }) + "원";
  }

  function render() {
    var a = Number(amount.value);
    var s = Math.max(0, Number(spread.value) || 0) / 100;
    var p = Math.min(100, Math.max(0, Number(pref.value) || 0)) / 100;
    if (!isFinite(a) || !rate) return;
    var buying = side.value === "buy";
    var applied = rate * (1 + (buying ? 1 : -1) * s * (1 - p));
    var base = a * rate / unit;
    var total = a * applied / unit;
    out.rate.textContent = applied.toLocaleString("ko-KR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
    out.totalLabel.textContent = buying ? "필요한 원화" : "받는 원화";
    out.total.textContent = won(total);
    out.base.textContent = won(base);
    out.cost.textContent = won(Math.abs(total - base));
  }

  [amount, side, spread, pref].forEach(function (el) {
    el.addEventListener("input", render);
    el.addEventListener("change", render);
  });
  render();
})();
