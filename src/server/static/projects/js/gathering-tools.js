(function () {
  "use strict";

  const $ = id => document.getElementById(id);
  const numberFormat = new Intl.NumberFormat("ko-KR");
  const currencyFormat = new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 0 });

  function setStatus(element, message, isError) {
    element.textContent = message;
    element.classList.toggle("is-error", Boolean(isError));
  }

  function randomInt(max) {
    if (window.crypto && window.crypto.getRandomValues) {
      const limit = Math.floor(0x100000000 / max) * max;
      const value = new Uint32Array(1);
      do {
        window.crypto.getRandomValues(value);
      } while (value[0] >= limit);
      return value[0] % max;
    }
    return Math.floor(Math.random() * max);
  }

  function linesFrom(element, maxCount, maxLength) {
    const lines = element.value.split(/\r?\n/).map(line => line.trim()).filter(Boolean);
    if (lines.length < 2 || lines.length > maxCount) {
      throw new Error("참가자는 2명 이상 " + maxCount + "명 이하로 입력하세요.");
    }
    if (lines.some(name => Array.from(name).length > maxLength)) {
      throw new Error("이름은 " + maxLength + "자 이내로 입력하세요.");
    }
    const normalized = lines.map(name => name.normalize("NFKC").toLocaleLowerCase());
    if (new Set(normalized).size !== normalized.length) {
      throw new Error("같은 이름이 중복되었습니다. 구분할 수 있도록 이름을 바꿔 주세요.");
    }
    return lines;
  }

  document.querySelectorAll('[role="tab"]').forEach((tab, index, tabs) => {
    tab.addEventListener("click", () => selectTab(tab));
    tab.addEventListener("keydown", event => {
      let nextIndex;
      if (event.key === "ArrowRight") nextIndex = (index + 1) % tabs.length;
      if (event.key === "ArrowLeft") nextIndex = (index - 1 + tabs.length) % tabs.length;
      if (event.key === "Home") nextIndex = 0;
      if (event.key === "End") nextIndex = tabs.length - 1;
      if (nextIndex !== undefined) {
        event.preventDefault();
        selectTab(tabs[nextIndex]);
        tabs[nextIndex].focus();
      }
    });
  });

  function selectTab(selected) {
    document.querySelectorAll('[role="tab"]').forEach(tab => {
      const active = tab === selected;
      tab.setAttribute("aria-selected", String(active));
      tab.tabIndex = active ? 0 : -1;
      $(tab.getAttribute("aria-controls")).hidden = !active;
    });
  }

  const ladderBoard = $("ladder-board");
  const ladderStatus = $("ladder-status");
  let ladderPlayers = [];
  let ladderDestinations = [];
  let ladderRungs = [];

  function createLadder() {
    let people;
    let outcomes;
    try {
      people = linesFrom($("ladder-people"), 12, 24);
      outcomes = $("ladder-outcomes").value.split(/\r?\n/).map(value => value.trim());
      if (outcomes.length !== people.length || outcomes.some(value => !value)) {
        throw new Error("도착 결과는 참가자 수와 같은 개수로 입력하고, 빈 줄은 지워 주세요.");
      }
      if (outcomes.some(value => Array.from(value).length > 32)) {
        throw new Error("도착 결과는 32자 이내로 입력하세요.");
      }
    } catch (error) {
      ladderBoard.replaceChildren();
      setStatus(ladderStatus, error.message, true);
      return;
    }

    ladderPlayers = people;
    ladderDestinations = outcomes;
    const columns = people.length;
    const rowCount = 12;
    ladderRungs = Array.from({ length: rowCount }, () => {
      const row = Array(columns - 1).fill(false);
      for (let column = 0; column < row.length; column++) {
        if (!row[column] && randomInt(100) < 38) {
          row[column] = true;
          column++;
        }
      }
      return row;
    });

    renderLadder();
    setStatus(ladderStatus, "사다리를 만들었습니다. 위 이름을 눌러 결과를 확인하세요.", false);
  }

  function renderLadder(selectedIndex) {
    const columnGap = 90;
    const left = 48;
    const top = 14;
    const rowGap = 22;
    const width = left * 2 + (ladderPlayers.length - 1) * columnGap;
    const height = top * 2 + ladderRungs.length * rowGap;
    const svgNS = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(svgNS, "svg");
    svg.setAttribute("class", "ladder-svg");
    svg.setAttribute("width", String(width));
    svg.setAttribute("height", String(height));
    svg.setAttribute("viewBox", "0 0 " + width + " " + height);
    svg.setAttribute("role", "img");
    svg.setAttribute("aria-label", "참가자 " + ladderPlayers.length + "명의 사다리");

    function addLine(x1, y1, x2, y2, className) {
      const line = document.createElementNS(svgNS, "line");
      line.setAttribute("x1", String(x1));
      line.setAttribute("y1", String(y1));
      line.setAttribute("x2", String(x2));
      line.setAttribute("y2", String(y2));
      line.setAttribute("class", className);
      svg.appendChild(line);
    }

    for (let column = 0; column < ladderPlayers.length; column++) {
      const x = left + column * columnGap;
      addLine(x, top, x, height - top, "ladder-rail");
    }
    ladderRungs.forEach((row, rowIndex) => {
      row.forEach((hasRung, column) => {
        if (hasRung) {
          const y = top + (rowIndex + 0.5) * rowGap;
          addLine(left + column * columnGap, y, left + (column + 1) * columnGap, y, "ladder-rung");
        }
      });
    });

    if (selectedIndex !== undefined) {
      let column = selectedIndex;
      const points = [left + column * columnGap + "," + top];
      ladderRungs.forEach((row, rowIndex) => {
        const y = top + (rowIndex + 0.5) * rowGap;
        points.push((left + column * columnGap) + "," + y);
        if (row[column]) column++;
        else if (column > 0 && row[column - 1]) column--;
        points.push((left + column * columnGap) + "," + y);
      });
      points.push((left + column * columnGap) + "," + (height - top));
      const path = document.createElementNS(svgNS, "polyline");
      path.setAttribute("points", points.join(" "));
      path.setAttribute("class", "ladder-path");
      svg.appendChild(path);
      setStatus(ladderStatus, ladderPlayers[selectedIndex] + " → " + ladderDestinations[column], false);
    }

    const names = document.createElement("div");
    names.className = "ladder-names";
    names.style.gridTemplateColumns = "repeat(" + ladderPlayers.length + ", 90px)";
    ladderPlayers.forEach((name, index) => {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = name;
      button.title = name + "의 결과 보기";
      button.setAttribute("aria-pressed", String(index === selectedIndex));
      button.addEventListener("click", () => renderLadder(index));
      names.appendChild(button);
    });

    const outcomes = document.createElement("div");
    outcomes.className = "ladder-outcomes";
    outcomes.style.gridTemplateColumns = "repeat(" + ladderDestinations.length + ", 90px)";
    ladderDestinations.forEach(value => {
      const label = document.createElement("span");
      label.textContent = value;
      label.title = value;
      outcomes.appendChild(label);
    });
    ladderBoard.replaceChildren(names, svg, outcomes);
  }

  $("ladder-create").addEventListener("click", createLadder);

  $("team-shuffle").addEventListener("click", () => {
    const status = $("team-status");
    const results = $("team-results");
    results.replaceChildren();
    try {
      const people = linesFrom($("team-people"), 24, 24);
      const count = Number($("team-count").value);
      if (!Number.isInteger(count) || count < 2 || count > 12 || count > people.length) {
        throw new Error("팀 수는 2~12개이며 참가자 수보다 많을 수 없습니다.");
      }
      for (let index = people.length - 1; index > 0; index--) {
        const swapIndex = randomInt(index + 1);
        [people[index], people[swapIndex]] = [people[swapIndex], people[index]];
      }
      const teams = Array.from({ length: count }, () => []);
      people.forEach((person, index) => teams[index % count].push(person));
      teams.forEach((team, index) => {
        const card = document.createElement("article");
        card.className = "team-card";
        const title = document.createElement("h4");
        title.textContent = (index + 1) + "팀";
        const list = document.createElement("ol");
        team.forEach(person => {
          const item = document.createElement("li");
          item.textContent = person;
          list.appendChild(item);
        });
        card.append(title, list);
        results.appendChild(card);
      });
      setStatus(status, people.length + "명, " + count + "팀으로 나눴습니다. 팀 간 인원 차이는 최대 1명입니다.", false);
    } catch (error) {
      setStatus(status, error.message, true);
    }
  });

  const rouletteCanvas = $("roulette-wheel");
  const rouletteContext = rouletteCanvas.getContext("2d");
  const rouletteStatus = $("roulette-status");
  const wheelColors = ["#f5c451", "#79b8a4", "#f28a72", "#8ba8df", "#c79bd8", "#f1a95e", "#8ec7d0", "#df8cab", "#a9c77b", "#e7d276", "#a69be0", "#73b5d2"];
  let wheelRotation = 0;
  let wheelSpinning = false;

  function rouletteItems() {
    const items = $("roulette-options").value.split(/\r?\n/).map(value => value.trim()).filter(Boolean);
    if (items.length < 2 || items.length > 12) {
      throw new Error("룰렛 선택지는 2개 이상 12개 이하로 입력하세요.");
    }
    if (items.some(value => Array.from(value).length > 24)) {
      throw new Error("선택지는 한 항목당 24자 이내로 입력하세요.");
    }
    return items;
  }

  function drawWheel(items) {
    const context = rouletteContext;
    const center = rouletteCanvas.width / 2;
    const radius = center - 5;
    context.clearRect(0, 0, rouletteCanvas.width, rouletteCanvas.height);
    context.save();
    context.translate(center, center);
    const arc = Math.PI * 2 / items.length;
    items.forEach((item, index) => {
      const start = -Math.PI / 2 + index * arc;
      const end = start + arc;
      context.beginPath();
      context.moveTo(0, 0);
      context.arc(0, 0, radius, start, end);
      context.closePath();
      context.fillStyle = wheelColors[index % wheelColors.length];
      context.fill();
      context.strokeStyle = "#fff";
      context.lineWidth = 3;
      context.stroke();

      const middle = start + arc / 2;
      context.save();
      const flipLabel = Math.cos(middle) < 0;
      const labelX = radius * 0.58 * (flipLabel ? -1 : 1);
      const labelAngle = middle + (flipLabel ? Math.PI : 0);
      context.rotate(labelAngle);
      context.textAlign = "center";
      context.textBaseline = "middle";
      context.fillStyle = "#222";
      context.font = "bold 15px sans-serif";
      const label = Array.from(item).slice(0, 12).join("") + (Array.from(item).length > 12 ? "…" : "");
      context.fillText(label, labelX, 0, radius * 0.62);
      context.restore();
    });
    context.beginPath();
    context.arc(0, 0, 12, 0, Math.PI * 2);
    context.fillStyle = "#fff";
    context.fill();
    context.strokeStyle = "#555";
    context.stroke();
    context.restore();
    rouletteCanvas.setAttribute("aria-label", "룰렛 선택지: " + items.join(", "));
  }

  function refreshWheel() {
    try {
      if (!wheelSpinning) {
        wheelRotation = 0;
        rouletteCanvas.style.transition = "none";
        rouletteCanvas.style.transform = "rotate(0deg)";
      }
      drawWheel(rouletteItems());
      if (!wheelSpinning) setStatus(rouletteStatus, "선택지를 확인한 뒤 룰렛을 돌리세요.", false);
    } catch (error) {
      rouletteContext.clearRect(0, 0, rouletteCanvas.width, rouletteCanvas.height);
      rouletteCanvas.setAttribute("aria-label", "룰렛 선택지를 확인해 주세요.");
      setStatus(rouletteStatus, error.message, true);
    }
  }

  $("roulette-options").addEventListener("input", refreshWheel);
  $("roulette-spin").addEventListener("click", () => {
    if (wheelSpinning) return;
    let items;
    try {
      items = rouletteItems();
    } catch (error) {
      setStatus(rouletteStatus, error.message, true);
      return;
    }
    drawWheel(items);
    const selected = randomInt(items.length);
    const arc = Math.PI * 2 / items.length;
    const desired = -((selected + 0.5) * arc);
    const delta = ((desired - (wheelRotation % (Math.PI * 2))) % (Math.PI * 2) + Math.PI * 2) % (Math.PI * 2);
    wheelRotation += delta + Math.PI * 2 * 6;
    wheelSpinning = true;
    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    rouletteCanvas.style.transition = reducedMotion ? "none" : "transform 4.2s cubic-bezier(.12,.72,.16,1)";
    rouletteCanvas.style.transform = "rotate(" + (wheelRotation * 180 / Math.PI) + "deg)";
    setStatus(rouletteStatus, "결과를 고르는 중입니다…", false);
    let announced = false;
    let spinTimeout;
    const announce = () => {
      if (announced) return;
      announced = true;
      window.clearTimeout(spinTimeout);
      wheelSpinning = false;
      setStatus(rouletteStatus, "결과: " + items[selected], false);
    };
    if (reducedMotion) window.setTimeout(announce, 0);
    else {
      rouletteCanvas.addEventListener("transitionend", announce, { once: true });
      spinTimeout = window.setTimeout(announce, 5000);
    }
  });

  refreshWheel();

  const billPeople = $("bill-people");
  const expenseContainer = $("bill-expenses");
  const billStatus = $("bill-status");
  const billResults = $("bill-results");
  const billShareStatus = $("bill-share-status");
  const MAX_EXPENSES = 20;
  const MAX_AMOUNT = 1000000000000;

  function invalidateBillShare() {
    if (window.location.hash.startsWith("#bill=")) {
      window.history.replaceState(null, "", window.location.pathname + window.location.search);
    }
    $("bill-link").value = "";
    $("bill-link-wrap").hidden = true;
    billResults.replaceChildren();
    setStatus(billStatus, "내역이 바뀌었습니다. 다시 정산해 주세요.", false);
    setStatus(billShareStatus, "", false);
  }

  function participantNames() {
    return linesFrom(billPeople, 12, 24);
  }

  function syncPayerOptions() {
    let participants;
    try {
      participants = participantNames();
    } catch (error) {
      return;
    }
    expenseContainer.querySelectorAll(".expense-payer").forEach(select => {
      const previous = select.value;
      select.replaceChildren();
      participants.forEach((person, index) => {
        const option = document.createElement("option");
        option.value = String(index);
        option.textContent = person;
        select.appendChild(option);
      });
      if (previous !== "" && participants[Number(previous)]) select.value = previous;
    });
  }

  function addExpense(data) {
    if (expenseContainer.children.length >= MAX_EXPENSES) {
      setStatus(billStatus, "지출은 한 정산에 최대 " + MAX_EXPENSES + "건까지 추가할 수 있습니다.", true);
      return;
    }
    const row = document.createElement("div");
    row.className = "bill-expense";

    function createField(labelText, control) {
      const label = document.createElement("label");
      label.appendChild(document.createTextNode(labelText));
      label.appendChild(control);
      return label;
    }

    const description = document.createElement("input");
    description.type = "text";
    description.className = "expense-description";
    description.maxLength = 60;
    description.placeholder = "예: 저녁 식사";
    description.value = data ? data.description : "";

    const amount = document.createElement("input");
    amount.type = "number";
    amount.className = "expense-amount";
    amount.min = "1";
    amount.max = String(MAX_AMOUNT);
    amount.step = "1";
    amount.inputMode = "numeric";
    amount.placeholder = "예: 45000";
    amount.value = data ? String(data.amount) : "";

    const payer = document.createElement("select");
    payer.className = "expense-payer";
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "gathering-secondary";
    remove.textContent = "삭제";
    remove.setAttribute("aria-label", "지출 삭제");
    remove.addEventListener("click", () => {
      row.remove();
      invalidateBillShare();
    });

    row.append(
      createField("지출 내용", description),
      createField("금액 (원)", amount),
      createField("결제한 사람", payer),
      remove
    );
    expenseContainer.appendChild(row);
    syncPayerOptions();
    if (data && Number.isInteger(data.payer)) payer.value = String(data.payer);
  }

  billPeople.addEventListener("input", () => {
    syncPayerOptions();
    invalidateBillShare();
  });
  expenseContainer.addEventListener("input", invalidateBillShare);
  expenseContainer.addEventListener("change", invalidateBillShare);
  $("bill-add-expense").addEventListener("click", () => {
    invalidateBillShare();
    addExpense();
  });
  addExpense({ description: "점심 식사", amount: 30000, payer: 0 });

  function readBill() {
    const people = participantNames();
    const rows = Array.from(expenseContainer.querySelectorAll(".bill-expense"));
    if (!rows.length) throw new Error("정산할 지출을 하나 이상 추가하세요.");
    const expenses = rows.map((row, index) => {
      const description = row.querySelector(".expense-description").value.trim();
      const amount = Number(row.querySelector(".expense-amount").value);
      const payer = Number(row.querySelector(".expense-payer").value);
      if (!description || Array.from(description).length > 60) {
        throw new Error((index + 1) + "번째 지출의 내용을 1~60자로 입력하세요.");
      }
      if (!Number.isSafeInteger(amount) || amount < 1 || amount > MAX_AMOUNT) {
        throw new Error((index + 1) + "번째 금액은 1원 이상 " + numberFormat.format(MAX_AMOUNT) + "원 이하의 정수로 입력하세요.");
      }
      if (!Number.isInteger(payer) || payer < 0 || payer >= people.length) {
        throw new Error("각 지출의 결제한 사람을 참석자 중에서 선택하세요.");
      }
      return { description, amount, payer };
    });
    const total = expenses.reduce((sum, expense) => sum + expense.amount, 0);
    if (!Number.isSafeInteger(total)) throw new Error("총액이 계산할 수 있는 범위를 넘었습니다.");
    return { people, expenses, total };
  }

  function personalShareFor(personIndex, peopleCount, expenses) {
    let remainderCursor = 0;
    return expenses.reduce((total, expense) => {
      const remainder = expense.amount % peopleCount;
      const distance = (personIndex - remainderCursor + peopleCount) % peopleCount;
      remainderCursor = (remainderCursor + remainder) % peopleCount;
      return total + Math.floor(expense.amount / peopleCount) + (distance < remainder ? 1 : 0);
    }, 0);
  }

  function calculateBill() {
    let bill;
    try {
      bill = readBill();
    } catch (error) {
      billResults.replaceChildren();
      setStatus(billStatus, error.message, true);
      return null;
    }

    const balances = bill.people.map(() => 0);
    let remainderCursor = 0;
    bill.expenses.forEach(expense => {
      balances[expense.payer] += expense.amount;
      const eachShare = Math.floor(expense.amount / bill.people.length);
      const remainder = expense.amount % bill.people.length;
      balances.forEach((_, index) => {
        const distance = (index - remainderCursor + bill.people.length) % bill.people.length;
        balances[index] -= eachShare + (distance < remainder ? 1 : 0);
      });
      remainderCursor = (remainderCursor + remainder) % bill.people.length;
    });
    if (!Number.isSafeInteger(balances.reduce((sum, value) => sum + value, 0))) {
      billResults.replaceChildren();
      setStatus(billStatus, "정산 금액의 합계가 너무 커 계산할 수 없습니다.", true);
      return null;
    }

    const debtors = balances.map((amount, index) => ({ index, amount: -amount }))
      .filter(entry => entry.amount > 0).sort((a, b) => b.amount - a.amount);
    const creditors = balances.map((amount, index) => ({ index, amount }))
      .filter(entry => entry.amount > 0).sort((a, b) => b.amount - a.amount);
    const transfers = [];
    let debtorIndex = 0;
    let creditorIndex = 0;
    while (debtorIndex < debtors.length && creditorIndex < creditors.length) {
      const debtor = debtors[debtorIndex];
      const creditor = creditors[creditorIndex];
      const amount = Math.min(debtor.amount, creditor.amount);
      transfers.push({ from: debtor.index, to: creditor.index, amount });
      debtor.amount -= amount;
      creditor.amount -= amount;
      if (debtor.amount === 0) debtorIndex++;
      if (creditor.amount === 0) creditorIndex++;
    }

    const summary = document.createElement("p");
    summary.className = "bill-summary";
    summary.textContent = "총 " + currencyFormat.format(bill.total) + "원 · " + bill.people.length
      + "명 · 1인당 평균 약 " + currencyFormat.format(bill.total / bill.people.length) + "원";

    const shares = document.createElement("div");
    shares.className = "bill-share-list";
    balances.forEach((balance, index) => {
      const item = document.createElement("span");
      const personalShare = personalShareFor(index, bill.people.length, bill.expenses);
      item.textContent = bill.people[index] + " 부담 " + currencyFormat.format(personalShare) + "원";
      shares.appendChild(item);
    });

    const transferList = document.createElement("ul");
    transferList.className = "bill-transfers";
    if (!transfers.length) {
      const item = document.createElement("li");
      item.textContent = "주고받을 금액이 없습니다. 정산이 끝났습니다.";
      transferList.appendChild(item);
    }
    transfers.forEach(transfer => {
      const item = document.createElement("li");
      const from = document.createElement("strong");
      from.textContent = bill.people[transfer.from];
      const to = document.createElement("strong");
      to.textContent = bill.people[transfer.to];
      item.append(from, document.createTextNode(" → "), to,
        document.createTextNode(" · " + currencyFormat.format(transfer.amount) + "원"));
      transferList.appendChild(item);
    });

    billResults.replaceChildren(summary, shares, transferList);
    setStatus(billStatus, "원 단위까지 맞춰 정산했습니다. 송금 내역을 확인하세요.", false);
    return bill;
  }

  $("bill-calculate").addEventListener("click", calculateBill);

  function encodeShareData(bill) {
    const payload = {
      version: 1,
      people: bill.people,
      expenses: bill.expenses.map(expense => [expense.description, expense.amount, expense.payer]),
    };
    const bytes = new TextEncoder().encode(JSON.stringify(payload));
    let binary = "";
    bytes.forEach(byte => { binary += String.fromCharCode(byte); });
    return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
  }

  function decodeShareData(encoded) {
    if (encoded.length > 16000 || !/^[A-Za-z0-9_-]+$/.test(encoded)) {
      throw new Error("공유 링크의 형식이 올바르지 않습니다.");
    }
    const base64 = encoded.replace(/-/g, "+").replace(/_/g, "/");
    const binary = atob(base64 + "=".repeat((4 - base64.length % 4) % 4));
    const bytes = Uint8Array.from(binary, character => character.charCodeAt(0));
    const payload = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    if (!payload || payload.version !== 1 || !Array.isArray(payload.people)
      || !Array.isArray(payload.expenses) || payload.expenses.length < 1
      || payload.expenses.length > MAX_EXPENSES) {
      throw new Error("이 공유 링크의 정산 데이터는 지원하지 않는 형식입니다.");
    }
    const normalized = payload.people.map(person => String(person).normalize("NFKC").toLocaleLowerCase());
    if (payload.people.length < 2 || payload.people.length > 12
      || payload.people.some(person => typeof person !== "string" || !person.trim() || Array.from(person).length > 24)
      || new Set(normalized).size !== normalized.length) {
      throw new Error("공유 링크에 유효하지 않은 참석자 정보가 있습니다.");
    }
    const expenses = payload.expenses.map(entry => {
      if (!Array.isArray(entry) || entry.length !== 3 || typeof entry[0] !== "string"
        || !entry[0].trim() || Array.from(entry[0]).length > 60
        || !Number.isSafeInteger(entry[1]) || entry[1] < 1 || entry[1] > MAX_AMOUNT
        || !Number.isInteger(entry[2]) || entry[2] < 0 || entry[2] >= payload.people.length) {
        throw new Error("공유 링크에 유효하지 않은 지출 정보가 있습니다.");
      }
      return { description: entry[0], amount: entry[1], payer: entry[2] };
    });
    if (!Number.isSafeInteger(expenses.reduce((sum, expense) => sum + expense.amount, 0))) {
      throw new Error("공유 링크의 정산 총액이 너무 큽니다.");
    }
    return { people: payload.people, expenses };
  }

  function restoreShareLink() {
    const match = window.location.hash.match(/^#bill=(.*)$/);
    if (!match) return;
    try {
      const bill = decodeShareData(match[1]);
      billPeople.value = bill.people.join("\n");
      expenseContainer.replaceChildren();
      bill.expenses.forEach(addExpense);
      selectTab($("tab-bill"));
      calculateBill();
      setStatus(billShareStatus, "공유받은 정산 내역을 불러왔습니다. 금액과 참석자를 확인하세요.", false);
    } catch (error) {
      selectTab($("tab-bill"));
      setStatus(billShareStatus, "정산 링크를 열 수 없습니다: " + error.message, true);
    }
  }

  $("bill-share").addEventListener("click", async () => {
    const bill = calculateBill();
    if (!bill) {
      setStatus(billShareStatus, "입력 오류를 먼저 고쳐야 공유 링크를 만들 수 있습니다.", true);
      return;
    }
    const url = new URL(window.location.href);
    url.hash = "bill=" + encodeShareData(bill);
    window.history.replaceState(null, "", url.toString());
    const shareUrl = url.toString();
    $("bill-link").value = shareUrl;
    $("bill-link-wrap").hidden = false;
    try {
      if (navigator.share) {
        await navigator.share({ title: "모임 한판 정산", text: "모임 정산 내역을 확인해 주세요.", url: shareUrl });
        setStatus(billShareStatus, "정산 링크를 공유했습니다.", false);
      } else if (navigator.clipboard && window.isSecureContext) {
        await navigator.clipboard.writeText(shareUrl);
        setStatus(billShareStatus, "정산 링크를 복사했습니다. 대화방에 붙여 넣어 보내세요.", false);
      } else {
        $("bill-link").focus();
        $("bill-link").select();
        setStatus(billShareStatus, "링크를 선택했습니다. 복사해서 보내세요.", false);
      }
    } catch (error) {
      if (error.name === "AbortError") {
        setStatus(billShareStatus, "공유를 취소했습니다. 아래 링크를 복사해 직접 보낼 수 있습니다.", false);
      } else {
        $("bill-link").focus();
        $("bill-link").select();
        setStatus(billShareStatus, "자동 공유에 실패했습니다. 아래 링크를 복사해 보내세요.", true);
      }
    }
  });

  restoreShareLink();
})();
