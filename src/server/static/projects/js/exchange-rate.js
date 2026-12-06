(function () {
  "use strict";

  // Chart period tabs.
  document.querySelectorAll("[data-chart]").forEach(function (button) {
    button.addEventListener("click", function () {
      var key = button.getAttribute("data-chart");
      document.querySelectorAll("[data-chart]").forEach(function (b) {
        b.setAttribute("aria-pressed", String(b === button));
      });
      document.querySelectorAll("[data-chart-panel]").forEach(function (panel) {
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
