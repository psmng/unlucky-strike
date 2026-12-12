(function () {
  "use strict";

  // CD 판본 해독기: CD 안쪽 링의 IFPI SID 코드, 매트릭스 문구, 바코드를 읽어
  // 공장·생산 시기·초판/재판 단서를 돌려줍니다. 표는 서버(src/cdcode.rs)가
  // 페이지에 JSON으로 넣어 주고, 해독은 모두 브라우저에서 합니다.

  // 몰드 코드 뒤 두 자리(공장이 정하는 금형 번호)는 I·O·S·Q를 쓰지 않습니다.
  // 손으로 옮기다 헷갈리기 쉬운 글자를 그 자리에서만 고칩니다(공장 번호에는 I, O도 쓰입니다).
  const FIX = { O: "0", I: "1", Q: "0", S: "5" };
  const CONF_LABEL = { high: "확신 높음", mid: "확신 보통", low: "확신 낮음" };

  function normalize(text) {
    return String(text || "")
      .toUpperCase()
      .replace(/[‐-―]/g, "-")
      .replace(/\s+/g, " ")
      .trim();
  }

  function fixMould(code) {
    const head = code.slice(0, code.length - 2);
    const tail = code.slice(-2).replace(/[OIQS]/g, (c) => FIX[c]);
    return head + tail;
  }

  // "LO41"처럼 숫자 자리에 O, I를 적었으면 숫자형 L코드로 고칩니다.
  function fixMastering(code) {
    const rest = code.slice(1).replace(/[OI]/g, (c) => FIX[c]);
    return /^\d{3}$/.test(rest) ? "L" + rest : code;
  }

  // "IFPI L553", "IFPI9407", "IFPI: 0110" 같은 표기를 찾습니다. 허브 칸은 "9407"처럼 IFPI 없이 적어도 받습니다.
  function findSid(text, bareOk) {
    const found = [];
    const re = /IFPI\s*[:\-]?\s*([A-Z0-9]{4,5})(?![A-Z0-9])/g;
    let m;
    while ((m = re.exec(text)) !== null) found.push(m[1]);
    if (!found.length && bareOk) {
      const bare = text.replace(/\s+/g, "");
      if (/^[A-Z0-9]{4,5}$/.test(bare)) found.push(bare);
    }
    return found;
  }

  function stripSid(text) {
    return text.replace(/IFPI\s*[:\-]?\s*[A-Z0-9]{4,5}(?![A-Z0-9])/g, " ");
  }

  function lookupMastering(code, data) {
    const raw = code;
    const fixed = fixMastering(code);
    const rest = fixed.slice(1);
    const clue = { kind: "mastering", code: "IFPI " + fixed, raw: "IFPI " + raw, from: data.sidStart, to: null };
    if (fixed !== raw) clue.corrected = true;
    if (/^\d{3}$/.test(rest)) {
      const n = Number(rest);
      const block = data.blocks.find((b) => n >= b.from && n <= b.to);
      if (block) {
        clue.plant = block.plant;
        clue.place = block.place;
        clue.confidence = block.confidence;
        clue.text = "L" + pad(block.from) + "~L" + pad(block.to) + " 블록에 속하는 마스터링(글래스 마스터 제작) 장비 코드입니다.";
      } else {
        clue.confidence = "low";
        clue.text = "숫자형 L코드(L001~L999)지만 이 표에 없는 블록입니다. 공장을 특정하지 못했습니다.";
      }
      return clue;
    }
    const exact = data.lcodes.find((c) => c.code === fixed);
    if (exact) {
      clue.plant = exact.plant;
      clue.place = exact.place;
      clue.confidence = exact.confidence;
      clue.text = "공장이 알려진 알파벳형 L코드입니다. 알파벳형은 보통 숫자형보다 나중에 발급됐습니다.";
      return clue;
    }
    clue.confidence = "low";
    clue.text = rest.length === 4
      ? "5자리 L코드입니다. 이 표에 없는 코드라 공장을 특정하지 못했습니다."
      : "알파벳이 섞인 L코드는 보통 숫자형보다 나중에 발급된 형식입니다. 이 표에 없는 코드라 공장을 특정하지 못했습니다.";
    return clue;
  }

  function lookupMould(code, data, fromHub) {
    const fixed = fixMould(code);
    const clue = { kind: "mould", code: "IFPI " + fixed, raw: "IFPI " + code, from: data.sidStart, to: null };
    if (fixed !== code) clue.corrected = true;
    const prefix = fixed.slice(0, 2);
    const hit = data.mould.find((m) => m.prefix === prefix);
    if (fixed.length === 5) {
      clue.text = "5자리 몰드 코드는 앞 3자리가 공장 번호입니다. 앞 2자리로 찾은 결과라 참고만 하세요.";
      clue.confidence = "low";
      if (hit) {
        clue.plant = hit.plant;
        clue.place = hit.place;
      }
      return clue;
    }
    if (hit) {
      clue.plant = hit.plant;
      clue.place = hit.place;
      clue.confidence = hit.confidence;
      clue.text = "앞 두 자리 " + prefix + "는 실제로 디스크를 찍어 낸(프레스) 공장 번호이고, 뒤 두 자리 " + fixed.slice(2) + "는 그 공장의 금형 번호입니다.";
    } else {
      clue.confidence = "low";
      clue.text = "앞 두 자리 " + prefix + "는 이 표에 없는 공장 번호입니다.";
    }
    if (!fromHub && prefix[0] === "L") clue.text += " L로 시작하지만 L코드가 아니라 몰드 코드로 읽었습니다.";
    return clue;
  }

  function pad(n) {
    return String(n).padStart(3, "0");
  }

  function matchSigns(text, data) {
    const clues = [];
    for (const s of data.signs) {
      // "PDO"처럼 더 자세한 문구("MADE IN W. GERMANY BY PDO")에 이미 들어 있는 일반 문구는 건너뜁니다.
      if (clues.some((c) => c.code.includes(s.label))) continue;
      if (new RegExp(s.pattern, "i").test(text)) {
        clues.push({
          kind: "matrix",
          code: s.label,
          plant: s.plant,
          from: s.from,
          to: s.to,
          confidence: s.confidence,
          text: s.note || "",
        });
      }
    }
    return clues;
  }

  // 일본 1980년대 품번은 가격을 앞뒤에 넣었습니다(35DP-1 = 3,500엔, CP32-5001 = 3,200엔).
  function japanesePriceCode(text) {
    const m = text.match(/(?:^|[^A-Z0-9])(?:(2[5-9]|3[0-8])([A-Z]{2})[- ]?\d{1,5}|([A-Z]{2})(2[5-9]|3[0-8])-\d{3,4})(?![A-Z0-9])/);
    if (!m) return null;
    const price = Number(m[1] || m[4]) * 100;
    return {
      kind: "catalog",
      code: m[0].replace(/^[^A-Z0-9]/, ""),
      plant: "일본 음반사 품번",
      from: 1982,
      to: 1991,
      confidence: "low",
      text: "숫자 두 자리가 가격(" + price.toLocaleString("ko-KR") + "엔)을 뜻하는 일본 1980년대식 품번으로 보입니다. 1990년대에는 영문 네 글자 품번(예: TOCP, SRCS)이 흔해졌습니다.",
    };
  }

  function stamperClues(text) {
    const clues = [];
    const ms = text.match(/(?:^|[^A-Z0-9])M ?(\d{1,3}) ?S ?(\d{1,3})(?![A-Z0-9])/);
    if (ms) {
      clues.push({
        kind: "stamper",
        code: "M" + ms[1] + "S" + ms[2],
        confidence: "mid",
        text: "마더 " + ms[1] + "번, 스탬퍼 " + ms[2] + "번이라는 표시입니다. 숫자가 작을수록 마스터에서 처음 뽑은 금형에 가깝습니다.",
      });
    }
    const jp = text.match(/(?:^|[^A-Z0-9\-])(\d{1,2})([A-Z])(\d{1,2})(?![A-Z0-9])/);
    if (jp) {
      clues.push({
        kind: "stamper",
        code: jp[1] + jp[2] + jp[3],
        confidence: "low",
        text: "일본 공장 일부가 매트릭스 끝에 붙이는 마스터·스탬퍼 순번 표기일 수 있습니다(예: 1A1). 숫자가 작으면 이른 스탬퍼일 가능성이 있지만 공장마다 뜻이 달라 확정할 수 없습니다.",
      });
    }
    return clues;
  }

  // GTIN 체크 숫자: 오른쪽에서 두 번째 자리부터 3, 1, 3, 1 ... 가중치.
  function gtinValid(digits) {
    let sum = 0;
    for (let i = digits.length - 2, w = 3; i >= 0; i--, w = w === 3 ? 1 : 3) sum += Number(digits[i]) * w;
    return (10 - (sum % 10)) % 10 === Number(digits[digits.length - 1]);
  }

  function barcodeClue(input, data) {
    const digits = String(input || "").replace(/\D/g, "");
    if (!digits) return null;
    if (![8, 12, 13].includes(digits.length)) {
      return { kind: "barcode", code: digits, confidence: "low", text: "바코드는 보통 12자리(UPC) 또는 13자리(EAN)입니다. 자릿수를 확인해 주세요.", bad: true };
    }
    const valid = gtinValid(digits);
    const clue = { kind: "barcode", code: digits, confidence: valid ? "high" : "low" };
    if (!valid) {
      clue.text = "마지막 체크 숫자가 맞지 않습니다. 숫자를 잘못 옮겼을 수 있습니다.";
      clue.bad = true;
      return clue;
    }
    if (digits.length === 8) {
      clue.text = "8자리 EAN-8 바코드입니다. 체크 숫자는 맞습니다.";
      return clue;
    }
    const ean = digits.length === 12 ? "0" + digits : digits;
    const p = Number(ean.slice(0, 3));
    const hit = data.barcodes.find((b) => p >= b.from && p <= b.to);
    clue.plant = hit ? hit.region : "";
    clue.text = (digits.length === 12 ? "12자리 UPC(미국·캐나다식) 바코드" : "13자리 EAN 바코드") +
      "이고 체크 숫자가 맞습니다. " +
      (hit ? "앞자리 " + ean.slice(0, 3) + "는 " + hit.region + " 등록 번호입니다." : "앞자리 " + ean.slice(0, 3) + "는 이 표에 없는 국가 번호입니다.") +
      " 바코드 나라는 음반사가 바코드를 등록한 곳이라 CD를 찍은 나라와 다를 수 있습니다.";
    return clue;
  }

  function era(clues) {
    let lo = null;
    let hi = null;
    for (const c of clues) {
      if (c.from != null && (lo === null || c.from > lo)) lo = c.from;
      if (c.to != null && (hi === null || c.to < hi)) hi = c.to;
    }
    return { from: lo, to: hi, conflict: lo !== null && hi !== null && lo > hi };
  }

  function eraText(e) {
    if (e.conflict) return "단서끼리 시기가 맞지 않습니다";
    if (e.from !== null && e.to !== null) return e.from === e.to ? e.from + "년 무렵" : e.from + "~" + e.to + "년 무렵";
    if (e.from !== null) return e.from + "년 이후";
    if (e.to !== null) return e.to + "년 이전";
    return "알 수 없음";
  }

  function verdict(r, year) {
    const hasSid = r.mastering.length > 0 || r.mould.length > 0;
    const e = r.era;
    const notes = [];
    let level = "unknown";
    let title = "판단하기 어렵습니다";
    if (year) {
      if (e.from !== null && e.from > year + 1) {
        level = "reissue";
        title = "재프레스(나중에 다시 찍은 CD)일 가능성이 높습니다";
        notes.push("앨범은 " + year + "년에 나왔는데, 이 CD의 단서는 " + e.from + "년 이후에 만들어졌다고 말합니다.");
      } else if (e.to !== null && e.to < year) {
        level = "check";
        title = "발매 연도를 다시 확인해 주세요";
        notes.push("단서는 " + e.to + "년 이전 생산을 가리키는데 입력한 발매 연도는 " + year + "년입니다.");
      } else if (year < data_sid_start && !hasSid && (e.from !== null || e.to !== null)) {
        level = "early";
        title = "초판(첫 프레스) 시기와 맞는 CD입니다";
        notes.push("SID 코드가 없고 매트릭스 문구도 " + eraText(e) + " 생산을 가리킵니다. 다만 같은 시기에 여러 공장·여러 번 찍었을 수 있어 '첫 프레스'로 확정하지는 못합니다.");
      } else if (year < data_sid_start && !hasSid) {
        level = "early";
        title = "초판 시기와 어긋나는 단서는 없습니다";
        notes.push("SID 코드가 없어 1994년 이전 마스터일 수 있습니다. 매트릭스에 공장 문구가 있으면 함께 넣어 보세요.");
      } else if (year >= data_sid_start && !hasSid) {
        notes.push("1994년 이후 앨범인데 SID 코드가 없습니다. 일본 공장처럼 SID를 늦게 쓰거나 쓰지 않은 곳에서 만든 CD일 수 있습니다. 허브의 투명한 부분을 빛에 비춰 몰드 코드를 한 번 더 찾아보세요.");
      } else {
        notes.push("1994년 이후 발매 앨범은 SID 코드만으로 초판·재판을 가리기 어렵습니다. 같은 앨범의 다른 CD와 L코드, 몰드 코드, 매트릭스 끝 숫자를 비교해 보세요.");
      }
    } else if (hasSid) {
      notes.push("SID 코드가 있으니 " + data_sid_start + "년 이후에 만든 CD입니다. 앨범 최초 발매 연도를 넣으면 초판·재판 판단을 더해 드립니다.");
    } else {
      notes.push("앨범 최초 발매 연도를 넣으면 초판·재판 판단을 더해 드립니다.");
    }
    if (r.mould.length && !r.mastering.length) {
      notes.push("몰드 코드만 있고 L코드가 없습니다. L코드를 쓰기 전(또는 SID를 쓰지 않는 곳)에 만든 오래된 마스터로 나중에 찍은 CD일 수 있습니다. 미러 밴드를 다시 한 번 확인해 보세요.");
    }
    if (r.mastering.length && !r.mould.length) {
      notes.push("L코드만 찾았습니다. 몰드 코드는 가운데 투명한 플라스틱에 아주 작게 새겨져 있어 빛을 비스듬히 비춰야 보입니다.");
    }
    const mPlant = r.mastering.find((c) => c.plant);
    const pPlant = r.mould.find((c) => c.plant);
    if (mPlant && pPlant && mPlant.plant !== pPlant.plant) {
      notes.push("마스터링(" + mPlant.plant + ")과 프레스(" + pPlant.plant + ")를 다른 곳에서 한 것으로 보입니다. 흔한 일입니다.");
    }
    if (r.masterEra) {
      notes.push("매트릭스 문구는 " + eraText(r.masterEra) + "에 만든 마스터를 가리키는데 디스크에는 SID 코드가 있습니다. 옛 마스터(또는 그 금형)로 나중에 다시 찍은 CD로 보입니다.");
    } else if (e.conflict) {
      notes.push("단서끼리 시기가 겹치지 않습니다. 글자를 잘못 옮겼거나, 공장이 옛 문구가 든 마스터를 다시 쓴 경우일 수 있습니다.");
    }
    return { level: level, title: title, notes: notes };
  }

  let data_sid_start = 1994;

  function decode(input, data) {
    data_sid_start = data.sidStart;
    const mirror = normalize(input.mirror);
    const hub = normalize(input.hub);
    const year = Number(input.year) || null;
    const r = { mastering: [], mould: [], matrix: [], other: [], barcode: null, empty: !mirror && !hub && !input.barcode };
    const seen = new Set();
    for (const code of findSid(mirror, false)) {
      const clue = code[0] === "L" ? lookupMastering(code, data) : lookupMould(code, data, false);
      if (!seen.has(clue.code)) {
        seen.add(clue.code);
        (clue.kind === "mastering" ? r.mastering : r.mould).push(clue);
      }
    }
    const hubCodes = findSid(hub, true);
    const hubBare = hubCodes.length && !/IFPI/.test(hub);
    for (const code of hubCodes) {
      const clue = lookupMould(code, data, true);
      if (!seen.has(clue.code)) {
        seen.add(clue.code);
        r.mould.push(clue);
      }
    }
    const rest = stripSid(mirror + " / " + (hubBare ? "" : hub));
    r.matrix = matchSigns(rest, data);
    const jp = japanesePriceCode(rest);
    if (jp) r.other.push(jp);
    r.other.push(...stamperClues(rest));
    r.barcode = barcodeClue(input.barcode, data);
    const sid = r.mastering.concat(r.mould);
    const dated = sid.concat(r.matrix, r.other);
    r.era = era(dated);
    if (r.era.conflict && sid.length) {
      // SID가 찍혀 있으면 디스크는 도입 뒤에 만든 것입니다. 옛 문구는 마스터를 만든 시기로 봅니다.
      r.masterEra = era(r.matrix.concat(r.other));
      r.era = { from: era(sid).from, to: null, conflict: false };
    }
    r.verdict = verdict(r, year);
    r.found = dated.length + (r.barcode ? 1 : 0);
    return r;
  }

  // Node(검증 스크립트)에서는 해독 함수만 내보냅니다.
  if (typeof module !== "undefined" && module.exports) {
    module.exports = { decode, gtinValid, normalize };
    return;
  }

  const app = document.getElementById("cdp-app");
  const dataEl = document.getElementById("cdp-data");
  if (!app || !dataEl) return;
  const DATA = JSON.parse(dataEl.textContent);
  const $ = (id) => document.getElementById(id);
  const fields = { mirror: $("cdp-mirror"), hub: $("cdp-hub"), year: $("cdp-year"), barcode: $("cdp-barcode") };
  const out = $("cdp-result");
  const error = $("cdp-error");

  const EXAMPLES = {
    pdo: { mirror: "MADE IN W.GERMANY BY PDO 831 563-2 02 ★", hub: "", year: "1987", barcode: "" },
    dadc: { mirror: "DADC AUSTRIA  A0100412345-0101  11  A1  IFPI L553", hub: "IFPI 9407", year: "1991", barcode: "" },
    skc: { mirror: "IFPI L583 DRMCD-1234 1-1-1", hub: "IFPI 9812", year: "1998", barcode: "8801234567893" },
  };

  function el(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    return node;
  }

  function placeText(c) {
    return [c.plant, c.place].filter(Boolean).join(" · ");
  }

  function clueItem(c) {
    const li = el("li", "cdp-clue");
    const head = el("div", "cdp-clue-head");
    head.appendChild(el("code", null, c.code));
    if (c.confidence) head.appendChild(el("span", "cdp-badge cdp-" + c.confidence, CONF_LABEL[c.confidence]));
    li.appendChild(head);
    const where = placeText(c);
    if (where) li.appendChild(el("strong", "cdp-plant", where));
    if (c.text) li.appendChild(el("p", null, c.text));
    if (c.corrected) li.appendChild(el("p", "cdp-fix", "입력하신 " + c.raw + "에서 그 자리에 쓰지 않는 글자(O, I, S, Q)를 숫자로 고쳐 읽었습니다."));
    if (c.kind !== "barcode" && (c.from != null || c.to != null)) {
      li.appendChild(el("small", "muted", "시기 단서: " + eraText({ from: c.from == null ? null : c.from, to: c.to == null ? null : c.to, conflict: false })));
    }
    return li;
  }

  function section(title, clues) {
    if (!clues.length) return null;
    const wrap = el("section", "cdp-group");
    wrap.appendChild(el("h3", null, title));
    const ul = el("ul", "cdp-clues");
    clues.forEach((c) => ul.appendChild(clueItem(c)));
    wrap.appendChild(ul);
    return wrap;
  }

  function render(r) {
    out.replaceChildren();
    const v = r.verdict;
    const box = el("div", "cdp-verdict cdp-v-" + v.level);
    box.appendChild(el("p", "cdp-verdict-title", v.title));
    const dl = el("dl", "loan-results");
    const row = (k, val) => {
      const d = el("div");
      d.appendChild(el("dt", null, k));
      d.appendChild(el("dd", null, val));
      dl.appendChild(d);
    };
    row("생산 시기", eraText(r.era));
    const m = r.mastering.find((c) => c.plant);
    const p = r.mould.find((c) => c.plant);
    const sign = r.matrix.find((c) => c.plant && c.kind === "matrix" && !/표기$/.test(c.plant));
    row("마스터링", m ? placeText(m) : sign ? sign.plant : r.mastering.length ? "알 수 없음" : "코드 없음");
    row("프레스", p ? placeText(p) : r.mould.length ? "알 수 없음" : "코드 없음");
    box.appendChild(dl);
    const ul = el("ul", "cdp-notes");
    v.notes.forEach((n) => ul.appendChild(el("li", null, n)));
    box.appendChild(ul);
    out.appendChild(box);

    [
      section("마스터링 SID 코드(L코드)", r.mastering),
      section("몰드 SID 코드", r.mould),
      section("매트릭스 문구", r.matrix),
      section("품번·스탬퍼 표시", r.other),
      section("바코드", r.barcode ? [r.barcode] : []),
    ].forEach((s) => s && out.appendChild(s));

    if (!r.found) {
      out.appendChild(el("p", "cdp-empty", "알아본 코드가 없습니다. 'IFPI'로 시작하는 글자, 공장 이름(예: MADE IN ... BY ...), 품번을 보이는 그대로 옮겨 적어 보세요. 이 표에 없는 공장이거나 SID를 쓰지 않은 CD일 수도 있습니다."));
    }
  }

  function run(track) {
    const input = { mirror: fields.mirror.value, hub: fields.hub.value, year: fields.year.value, barcode: fields.barcode.value };
    const y = Number(input.year);
    if (input.year && (!Number.isInteger(y) || y < 1982 || y > 2100)) {
      error.textContent = "발매 연도는 1982년(CD가 처음 나온 해)부터 넣을 수 있습니다.";
      return;
    }
    const r = decode(input, DATA);
    if (r.empty) {
      error.textContent = "CD 안쪽 링에 새겨진 글자를 한 칸 이상 입력해 주세요.";
      out.replaceChildren();
      return;
    }
    error.textContent = "";
    render(r);
    if (track) {
      window.dataLayer = window.dataLayer || [];
      window.dataLayer.push({ event: "tool_use", tool: "cd-pressing-decoder", action: "decode" });
    }
  }

  $("cdp-form").addEventListener("submit", (event) => {
    event.preventDefault();
    run(true);
  });
  app.querySelectorAll("[data-example]").forEach((button) => {
    button.addEventListener("click", () => {
      const ex = EXAMPLES[button.dataset.example];
      Object.keys(fields).forEach((k) => (fields[k].value = ex[k]));
      run(false);
    });
  });
  $("cdp-clear").addEventListener("click", () => {
    Object.keys(fields).forEach((k) => (fields[k].value = ""));
    error.textContent = "";
    out.replaceChildren();
    fields.mirror.focus();
  });
})();
