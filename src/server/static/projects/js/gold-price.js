(function () {
  "use strict";

  const VAT = 0.1;
  const form = document.getElementById("gold-calc");
  if (!form) return;

  const weight = document.getElementById("gold-weight");
  const unit = document.getElementById("gold-unit");
  const purity = document.getElementById("gold-purity");
  const vat = document.getElementById("gold-vat");
  const result = document.getElementById("gold-result");
  const price = Number(form.dataset.price); // won per gram of pure gold
  const won = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });
  const plain = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 3 });
  let tracked = false;

  function goldValue(grams, share, withVat) {
    return price * grams * share * (withVat ? 1 + VAT : 1);
  }

  function render() {
    const amount = Number(weight.value);
    if (weight.value.trim() === "" || !Number.isFinite(amount) || amount < 0) {
      result.textContent = "0 이상의 무게를 입력하세요.";
      return false;
    }
    const grams = amount * Number(unit.value);
    const small = document.createElement("small");
    small.textContent = plain.format(grams) + "g × " + purity.selectedOptions[0].textContent +
      (vat.checked ? ", 부가세 포함" : ", 부가세 별도");
    result.replaceChildren(won.format(goldValue(grams, Number(purity.value), vat.checked)) + "원 ", small);
    return true;
  }

  function onInput() {
    if (!render() || tracked || !window.dataLayer) return;
    tracked = true;
    window.dataLayer.push({ event: "tool_use", tool: "gold-price", action: "calculate" });
  }

  form.addEventListener("input", onInput);
  form.addEventListener("submit", function (event) { event.preventDefault(); });
  render();
})();
