// Dividend calculator for the ETF list and detail pages: per-share
// distributions from the page (DB), shares and price from the user. Nothing
// is sent to the server.
(function () {
  "use strict";

  var dataEl = document.getElementById("etf-calc-data");
  var form = document.getElementById("etf-calc");
  if (!dataEl || !form) return;
  var data = JSON.parse(dataEl.textContent);
  var $ = function (id) { return document.getElementById(id); };
  var won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  var num2 = new Intl.NumberFormat("ko-KR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  var used = false;

  function etf() {
    var t = $("etf-calc-ticker").value;
    for (var i = 0; i < data.etfs.length; i++) if (data.etfs[i].ticker === t) return data.etfs[i];
    return data.etfs[0];
  }

  function money(v, cur) {
    if (cur === "KRW") return won.format(v) + "원";
    return (cur === "USD" ? "$" : "") + num2.format(v) + (cur === "USD" ? "" : " " + cur);
  }

  function val(id) {
    var v = parseFloat($(id).value);
    return isFinite(v) && v >= 0 ? v : null;
  }

  // Fill rate and tax defaults for the chosen ETF; keep "ttm" only when known.
  function defaults() {
    var e = etf();
    var rate = e.currency === "KRW" ? 1 : data.rates[e.currency];
    $("etf-calc-rate").value = rate ? rate : "";
    $("etf-calc-rate").disabled = e.currency === "KRW";
    $("etf-calc-tax").value = e.tax;
    var ttmOpt = $("etf-calc-basis").querySelector("option[value=ttm]");
    ttmOpt.disabled = e.ttm == null;
    if (e.ttm == null) $("etf-calc-basis").value = "latest";
  }

  function set(id, text) { $(id).textContent = text; }

  function calc() {
    var e = etf();
    var shares = val("etf-calc-shares") || 0;
    var rate = e.currency === "KRW" ? 1 : val("etf-calc-rate");
    var tax = Math.min(val("etf-calc-tax") || 0, 100) / 100;
    var perShareYear = $("etf-calc-basis").value === "ttm" && e.ttm != null
      ? e.ttm
      : (e.latest != null && e.per_year ? e.latest * e.per_year : null);
    var once = e.latest;
    var rows = [["once", once], ["month", perShareYear != null ? perShareYear / 12 : null], ["year", perShareYear]];
    rows.forEach(function (r) {
      var g = r[1] != null ? r[1] * shares : null;
      set("etf-o-" + r[0] + "-g", g != null ? money(g, e.currency) : "-");
      set("etf-o-" + r[0] + "-n", g != null ? money(g * (1 - tax), e.currency) : "-");
      var w = g != null && rate ? won.format(g * (1 - tax) * rate) + "원" : "-";
      set("etf-o-" + r[0] + "-w", w);
    });

    var notes = [];
    var price = val("etf-calc-price");
    if (perShareYear != null && price) {
      notes.push(e.ticker + " 배당수익률 " + num2.format(perShareYear / price * 100) + "% (세후 " +
        num2.format(perShareYear * (1 - tax) / price * 100) + "%)");
    }
    var goal = val("etf-calc-goal");
    if (goal && perShareYear && rate) {
      var need = Math.ceil(goal * 12 / (perShareYear * (1 - tax) * rate));
      var text = "월 " + won.format(goal) + "원을 받으려면 약 " + won.format(need) + "주";
      if (price) text += "(매수금 약 " + won.format(need * price * rate) + "원)";
      notes.push(text + "가 필요합니다");
    }
    if (perShareYear == null) notes.push("분배금 이력이 부족해 연간 금액을 계산할 수 없습니다");
    set("etf-calc-result", notes.join(" · "));
  }

  function track() {
    if (used) return;
    used = true;
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "etf", action: "calculate" });
  }

  form.addEventListener("submit", function (ev) { ev.preventDefault(); });
  form.addEventListener("input", function () { track(); calc(); });
  form.addEventListener("change", function (ev) {
    if (ev.target.id === "etf-calc-ticker") defaults();
    calc();
  });
  defaults();
  calc();
})();
