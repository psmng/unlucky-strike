(function () {
  "use strict";

  const textarea = document.getElementById("counter-text");
  const targetInput = document.getElementById("character-target");
  const draftState = document.getElementById("draft-state");
  const notice = document.getElementById("counter-notice");
  const DRAFT_KEY = "unluckystrike-character-counter-draft";
  const TARGET_KEY = "unluckystrike-character-counter-target";
  let updateTimer = null;
  let saveTimer = null;

  function graphemeCount(text) {
    if (typeof Intl !== "undefined" && typeof Intl.Segmenter === "function") {
      const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
      let count = 0;
      for (const segment of segmenter.segment(text)) count++;
      return count;
    }
    return Array.from(text).length;
  }

  function utf8Bytes(text) {
    return new TextEncoder().encode(text).byteLength;
  }

  function formatBytes(bytes) {
    if (bytes < 1024) return bytes + " B";
    if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KB";
    return (bytes / (1024 * 1024)).toFixed(1) + " MB";
  }

  function formatNumber(value) {
    return value.toLocaleString("ko-KR");
  }

  function countWords(text) {
    if (!text.trim()) return 0;
    if (typeof Intl !== "undefined" && typeof Intl.Segmenter === "function") {
      const segmenter = new Intl.Segmenter("ko", { granularity: "word" });
      let count = 0;
      for (const item of segmenter.segment(text)) {
        if (item.isWordLike) count++;
      }
      return count;
    }
    const korean = text.match(/[가-힣]+/g) || [];
    const latin = text.match(/[A-Za-z0-9]+(?:[-'][A-Za-z0-9]+)*|[^\s가-힣]+/g) || [];
    return korean.length + latin.length;
  }

  function countSentences(text) {
    const normalized = text.trim();
    if (!normalized) return 0;
    const segments = normalized
      .split(/[.!?。！？]+|\n+/)
      .map(segment => segment.trim())
      .filter(Boolean);
    return segments.length;
  }

  function updateCounter() {
    const text = textarea.value;
    const including = graphemeCount(text);
    const excluding = graphemeCount(text.replace(/\s/g, ""));
    const noBreak = graphemeCount(text.replace(/[\r\n]/g, ""));
    const words = countWords(text);
    const paragraphs = text.trim()
      ? text.replace(/\r\n/g, "\n").split(/\n\s*\n/).filter(part => part.trim()).length
      : 0;
    const lines = text.length ? text.replace(/\r\n/g, "\n").split("\n").length : 0;
    const sentences = countSentences(text);
    const bytes = utf8Bytes(text);

    document.getElementById("count-including").textContent = formatNumber(including);
    document.getElementById("count-excluding").textContent = formatNumber(excluding);
    document.getElementById("count-no-break").textContent = formatNumber(noBreak);
    document.getElementById("count-words").textContent = formatNumber(words);
    document.getElementById("count-paragraphs").textContent = formatNumber(paragraphs);
    document.getElementById("count-lines").textContent = formatNumber(lines);
    document.getElementById("count-sentences").textContent = formatNumber(sentences);
    document.getElementById("count-bytes").textContent = formatBytes(bytes);

    const readingSeconds = words ? Math.max(1, Math.ceil(words / 3.8)) : 0;
    const reading = readingSeconds < 60
      ? readingSeconds + "초"
      : Math.ceil(readingSeconds / 60) + "분";
    document.getElementById("count-reading").textContent = reading;

    const target = Math.max(1, Number(targetInput.value) || 1);
    const ratio = Math.min(100, including / target * 100);
    document.getElementById("target-progress").style.width = ratio.toFixed(2) + "%";
    const remaining = target - including;
    document.getElementById("target-status").textContent =
      remaining > 0
        ? "목표까지 " + formatNumber(remaining) + "자"
        : including === target
          ? "목표 글자수 달성"
          : "목표 초과 " + formatNumber(-remaining) + "자";

    scheduleSave();
  }

  function scheduleSave() {
    draftState.textContent = "저장 중...";
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      try {
        localStorage.setItem(DRAFT_KEY, textarea.value);
        localStorage.setItem(TARGET_KEY, targetInput.value);
        draftState.textContent = "자동 저장됨";
      } catch (error) {
        draftState.textContent = "자동 저장 불가";
      }
    }, 300);
  }

  function announce(message) {
    notice.textContent = message;
  }

  textarea.addEventListener("input", () => {
    clearTimeout(updateTimer);
    updateTimer = setTimeout(updateCounter, 40);
  });

  targetInput.addEventListener("input", updateCounter);

  document.querySelectorAll(".counter-presets button").forEach(button => {
    button.addEventListener("click", () => {
      targetInput.value = button.dataset.target;
      updateCounter();
    });
  });

  document.getElementById("counter-clear").addEventListener("click", () => {
    textarea.value = "";
    updateCounter();
    textarea.focus();
    announce("내용을 삭제했습니다.");
  });

  document.getElementById("counter-copy").addEventListener("click", async () => {
    if (!textarea.value) {
      announce("복사할 내용이 없습니다.");
      return;
    }
    try {
      await navigator.clipboard.writeText(textarea.value);
      announce("클립보드에 복사했습니다.");
    } catch (error) {
      textarea.select();
      if (document.execCommand("copy")) announce("클립보드에 복사했습니다.");
      else announce("복사에 실패했습니다.");
    }
  });

  document.getElementById("counter-trim").addEventListener("click", () => {
    textarea.value = textarea.value.trim();
    updateCounter();
    announce("양끝 공백을 제거했습니다.");
  });

  document.getElementById("counter-normalize").addEventListener("click", () => {
    textarea.value = textarea.value
      .replace(/\r\n?/g, "\n")
      .replace(/[ \t]+\n/g, "\n")
      .replace(/\n[ \t]+/g, "\n")
      .replace(/\n{3,}/g, "\n\n")
      .trim();
    updateCounter();
    announce("줄바꿈과 여분의 공백을 정리했습니다.");
  });

  document.getElementById("counter-download").addEventListener("click", () => {
    if (!textarea.value) {
      announce("저장할 내용이 없습니다.");
      return;
    }
    const blob = new Blob([textarea.value], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = "character-counter.txt";
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  });

  document.getElementById("counter-import").addEventListener("change", async event => {
    const file = event.target.files[0];
    if (!file) return;
    if (file.size > 5 * 1024 * 1024) {
      announce("TXT 파일은 5 MB 이하만 불러올 수 있습니다.");
      event.target.value = "";
      return;
    }
    try {
      textarea.value = await file.text();
      updateCounter();
      announce(file.name + "을 불러왔습니다.");
    } catch (error) {
      announce("TXT 파일을 읽지 못했습니다.");
    } finally {
      event.target.value = "";
    }
  });

  try {
    const savedDraft = localStorage.getItem(DRAFT_KEY);
    const savedTarget = localStorage.getItem(TARGET_KEY);
    if (savedDraft !== null) textarea.value = savedDraft;
    if (savedTarget !== null) targetInput.value = savedTarget;
  } catch (error) {
    draftState.textContent = "임시 저장 불가";
  }

  updateCounter();
})();
