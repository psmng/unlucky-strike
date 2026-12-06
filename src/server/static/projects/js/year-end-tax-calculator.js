(function () {
  "use strict";

  // 2026년 귀속 근로소득 연말정산 간이 추정 (소득세법 기준, 지방소득세 별도 10%).
  const won = new Intl.NumberFormat("ko-KR");
  const BASIC_PER_PERSON = 1500000;
  const RATES = { pension: 0.0475, health: 0.03595, care: 0.9448 / 7.19, employment: 0.009 };
  const PENSION_MONTHLY_MAX = 6590000;
  // [과세표준 상한, 세율, 누진공제]
  const BRACKETS = [
    [14000000, 0.06, 0], [50000000, 0.15, 1260000], [88000000, 0.24, 5760000],
    [150000000, 0.35, 15440000], [300000000, 0.38, 19940000], [500000000, 0.40, 25940000],
    [1000000000, 0.42, 35940000], [Infinity, 0.45, 65940000]
  ];
  let tracked = false;

  function read(id) {
    const raw = document.getElementById(id).value.trim();
    if (!raw) return 0;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 ? v : null;
  }

  function earnedIncomeDeduction(gross) {
    let d;
    if (gross <= 5000000) d = gross * 0.7;
    else if (gross <= 15000000) d = 3500000 + (gross - 5000000) * 0.4;
    else if (gross <= 45000000) d = 7500000 + (gross - 15000000) * 0.15;
    else if (gross <= 100000000) d = 12000000 + (gross - 45000000) * 0.05;
    else d = 14750000 + (gross - 100000000) * 0.02;
    return Math.floor(Math.min(d, 20000000));
  }

  function computedTax(base) {
    const [, rate, minus] = BRACKETS.find(([limit]) => base <= limit);
    return Math.max(Math.floor(base * rate - minus), 0);
  }

  function earnedIncomeCredit(tax, gross) {
    const credit = tax <= 1300000 ? tax * 0.55 : 715000 + (tax - 1300000) * 0.3;
    let limit;
    if (gross <= 33000000) limit = 740000;
    else if (gross <= 70000000) limit = Math.max(740000 - (gross - 33000000) * 0.008, 660000);
    else if (gross <= 120000000) limit = Math.max(660000 - (gross - 70000000) / 2, 500000);
    else limit = Math.max(500000 - (gross - 120000000) / 2, 200000);
    return Math.floor(Math.min(credit, limit));
  }

  // Lowest-rate spending absorbs the 25% threshold first.
  function cardDeduction(gross, credit, debit, special, kids) {
    const threshold = gross * 0.25;
    const parts = [[credit, 0.15], [debit, 0.3], [special, 0.4]];
    let left = threshold, total = 0, specialPart = 0;
    for (const [amount, rate] of parts) {
      const used = Math.min(amount, left);
      left -= used;
      const value = (amount - used) * rate;
      total += value;
      if (rate === 0.4) specialPart = value;
    }
    const high = gross > 70000000;
    const basicLimit = (high ? 2500000 : 3000000) + Math.min(kids, 2) * (high ? 250000 : 500000);
    const basic = Math.min(total, basicLimit);
    const extra = Math.min(total - basic, specialPart, high ? 2000000 : 3000000);
    return Math.floor(basic + extra);
  }

  function childCredit(n) {
    if (n <= 0) return 0;
    if (n === 1) return 250000;
    return 550000 + (n - 2) * 400000;
  }

  function calculate(input) {
    const gross = input.gross;
    const monthly = gross / 12;
    const pension = input.pension !== null ? input.pension
      : Math.floor(Math.min(monthly, PENSION_MONTHLY_MAX) * RATES.pension) * 12;
    const healthYear = Math.floor(gross * RATES.health);
    const insurance4 = input.insurance4 !== null ? input.insurance4
      : healthYear + Math.floor(healthYear * RATES.care) + Math.floor(gross * RATES.employment);

    const income = gross - earnedIncomeDeduction(gross);
    const card = cardDeduction(gross, input.credit, input.debit, input.special, input.cardKids);
    const common = BASIC_PER_PERSON * input.people + pension + card;

    const pensionAccount = Math.min(input.pensionSaving, 9000000) * (gross <= 55000000 ? 0.15 : 0.12);
    const rent = input.rentOk && gross <= 80000000
      ? Math.min(input.rent, 10000000) * (gross <= 55000000 ? 0.17 : 0.15) : 0;
    const medical = Math.max(input.medical - gross * 0.03, 0) * 0.15;
    const education = input.education * 0.15;
    const lifeInsurance = Math.min(input.lifeInsurance, 1000000) * 0.12;

    // Itemized (special deductions) versus the 130,000 won standard credit; keep the better one.
    function settle(itemized) {
      const base = Math.max(income - common - (itemized ? insurance4 : 0), 0);
      const tax = computedTax(base);
      const credits = earnedIncomeCredit(tax, gross) + childCredit(input.kids) + pensionAccount +
        (itemized ? medical + education + lifeInsurance + rent : 130000);
      return { base, tax, credits: Math.floor(credits), decided: Math.max(Math.floor(tax - credits), 0) };
    }
    const a = settle(true), b = settle(false);
    const best = b.decided < a.decided ? Object.assign(b, { standard: true }) : Object.assign(a, { standard: false });
    best.refund = input.paid - best.decided;
    best.income = income;
    best.pension = pension;
    best.insurance4 = insurance4;
    best.card = card;
    return best;
  }

  function set(id, text) {
    document.getElementById(id).textContent = text;
  }

  function update(event) {
    const ids = ["yt-gross", "yt-paid", "yt-people", "yt-kids", "yt-card-kids", "yt-credit", "yt-debit", "yt-special",
      "yt-pension-saving", "yt-rent", "yt-medical", "yt-education", "yt-life"];
    const values = {};
    for (const id of ids) {
      values[id] = read(id);
      if (values[id] === null) {
        set("yt-error", "금액과 인원은 0 이상의 숫자로 입력하세요.");
        return;
      }
    }
    const optional = id => document.getElementById(id).value.trim() === "" ? null : read(id);
    if (values["yt-gross"] <= 0 || values["yt-people"] < 1) {
      set("yt-error", "총급여와 본인을 포함한 기본공제 인원(1명 이상)을 입력하세요.");
      return;
    }
    set("yt-error", "");
    const r = calculate({
      gross: values["yt-gross"], paid: values["yt-paid"], people: Math.floor(values["yt-people"]),
      kids: Math.floor(values["yt-kids"]), cardKids: Math.floor(values["yt-card-kids"]),
      credit: values["yt-credit"], debit: values["yt-debit"], special: values["yt-special"],
      pensionSaving: values["yt-pension-saving"], rent: values["yt-rent"],
      rentOk: document.getElementById("yt-rent-ok").checked,
      medical: values["yt-medical"], education: values["yt-education"], lifeInsurance: values["yt-life"],
      pension: optional("yt-nps"), insurance4: optional("yt-ins")
    });
    set("yt-income", won.format(r.income) + "원");
    set("yt-auto", "국민연금 " + won.format(r.pension) + "원 · 건강·고용보험 " + won.format(r.insurance4) + "원");
    set("yt-card", won.format(r.card) + "원");
    set("yt-base", won.format(r.base) + "원");
    set("yt-tax", won.format(r.tax) + "원");
    set("yt-credits", won.format(r.credits) + "원" + (r.standard ? " (표준세액공제 적용)" : ""));
    set("yt-decided", won.format(r.decided) + "원");
    const local = Math.floor(r.refund * 0.1);
    set("yt-result", r.refund >= 0
      ? "환급 약 " + won.format(r.refund + local) + "원"
      : "추가 납부 약 " + won.format(-(r.refund + local)) + "원");
    set("yt-result-detail", "소득세 " + won.format(Math.abs(r.refund)) + "원 + 지방소득세 " + won.format(Math.abs(local)) + "원");
    if (event && !tracked && window.dataLayer) {
      tracked = true;
      window.dataLayer.push({ event: "tool_use", tool: "year-end-tax-calculator", action: "calculate" });
    }
  }

  document.querySelectorAll("#yt-form input").forEach(el => el.addEventListener("input", update));
  update();
})();
