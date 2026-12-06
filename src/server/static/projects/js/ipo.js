(function () {
  "use strict";

  // Subscription margin = shares x offer price x margin rate.
  var box = document.getElementById("ipo-calc");
  if (!box) return;
  var price = Number(box.getAttribute("data-price"));
  var shares = document.getElementById("ipo-shares");
  var margin = document.getElementById("ipo-margin");
  var result = document.getElementById("ipo-result");

  function won(value) {
    return Math.round(value).toLocaleString("ko-KR") + "원";
  }

  function render() {
    var n = Math.max(0, Math.floor(Number(shares.value) || 0));
    var rate = Math.min(100, Math.max(0, Number(margin.value) || 0)) / 100;
    result.textContent = n + "주 청약금액 " + won(n * price) + " · 필요한 증거금 " + won(n * price * rate);
  }

  shares.addEventListener("input", render);
  margin.addEventListener("input", render);
  render();
})();
