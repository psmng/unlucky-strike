import * as pdfjsLib from "https://cdn.jsdelivr.net/npm/pdfjs-dist@4.10.38/build/pdf.mjs";
import * as PDFLib from "https://cdn.jsdelivr.net/npm/pdf-lib@1.17.1/+esm";

pdfjsLib.GlobalWorkerOptions.workerSrc =
  "https://cdn.jsdelivr.net/npm/pdfjs-dist@4.10.38/build/pdf.worker.mjs";

const fileInput = document.getElementById("pdf-files");
const dropZone = document.getElementById("pdf-drop-zone");
const pageGrid = document.getElementById("pdf-pages");
const status = document.getElementById("pdf-status");
const downloadButton = document.getElementById("download-pdf");
const splitButton = document.getElementById("split-pages");
const splitEachButton = document.getElementById("split-each");
const removeButton = document.getElementById("remove-page");
const leftButton = document.getElementById("move-left");
const rightButton = document.getElementById("move-right");

const MAX_FILE_SIZE = 50 * 1024 * 1024;
const MAX_PAGES = 500;
let sources = [];
let pages = [];
let selectedId = null;
let draggedId = null;

function setStatus(message) {
  status.textContent = message;
}

function escapeHtml(value) {
  const element = document.createElement("div");
  element.textContent = String(value);
  return element.innerHTML;
}

function makeId() {
  return (crypto.randomUUID ? crypto.randomUUID() : Date.now() + "-" + Math.random());
}

function setControls() {
  const hasPages = pages.length > 0;
  downloadButton.disabled = !hasPages;
  splitButton.disabled = !hasPages;
  splitEachButton.disabled = !hasPages;
  removeButton.disabled = selectedId === null;
  const index = pages.findIndex(page => page.id === selectedId);
  leftButton.disabled = index <= 0;
  rightButton.disabled = index < 0 || index >= pages.length - 1;
}

async function loadFile(file) {
  if (file.type && file.type !== "application/pdf" && !file.name.toLowerCase().endsWith(".pdf")) {
    throw new Error(file.name + "은(는) PDF가 아닙니다.");
  }
  if (file.size > MAX_FILE_SIZE) {
    throw new Error(file.name + "은(는) 50 MB 제한을 초과했습니다.");
  }

  const bytes = new Uint8Array(await file.arrayBuffer());
  let pdfDocument;
  let pdfJsDocument;
  try {
    pdfDocument = await PDFLib.PDFDocument.load(bytes, {
      ignoreEncryption: false,
      updateMetadata: false
    });
  } catch (error) {
    throw new Error(file.name + "을(를) 열 수 없습니다. 암호 보호 또는 손상 여부를 확인하세요.");
  }

  const pageCount = pdfDocument.getPageCount();
  if (pages.length + pageCount > MAX_PAGES) {
    throw new Error(file.name + "의 페이지 수가 제한(" + MAX_PAGES + "쪽)을 초과했습니다.");
  }

  const source = { id: makeId(), name: file.name, pdfDocument, bytes };
  sources.push(source);

  try {
    pdfJsDocument = await pdfjsLib.getDocument({
      data: bytes.slice(),
      isEvalSupported: false,
      disableFontFace: false
    }).promise;
  } catch (error) {
    source.pdfJsDocument = null;
  }
  source.pdfJsDocument = pdfJsDocument || null;

  for (let pageIndex = 0; pageIndex < pageCount; pageIndex++) {
    pages.push({
      id: makeId(),
      sourceId: source.id,
      pageIndex,
      sourceName: source.name
    });
  }
}

async function addFiles(fileList) {
  const files = Array.from(fileList).filter(file =>
    file.type === "application/pdf" || file.name.toLowerCase().endsWith(".pdf")
  );
  if (!files.length) return;
  setStatus("PDF를 읽는 중...");
  downloadButton.disabled = true;
  splitButton.disabled = true;
  splitEachButton.disabled = true;

  for (const file of files) {
    try {
      await loadFile(file);
    } catch (error) {
      setStatus(error.message);
    }
  }
  renderPages();
  setControls();
  setStatus(pages.length + "개 페이지를 불러왔습니다.");
}

async function renderPageThumbnail(page, canvas) {
  const source = sources.find(item => item.id === page.sourceId);
  if (!source || !source.pdfJsDocument) return;
  try {
    const pdfPage = await source.pdfJsDocument.getPage(page.pageIndex + 1);
    const viewport = pdfPage.getViewport({ scale: 1 });
    const scale = Math.min(118 / viewport.width, 150 / viewport.height);
    const outputViewport = pdfPage.getViewport({ scale });
    canvas.width = Math.ceil(outputViewport.width);
    canvas.height = Math.ceil(outputViewport.height);
    await pdfPage.render({
      canvasContext: canvas.getContext("2d"),
      viewport: outputViewport
    }).promise;
  } catch (error) {
    const context = canvas.getContext("2d");
    context.fillStyle = "#ddd";
    context.fillRect(0, 0, canvas.width, canvas.height);
  }
}

function renderPages() {
  pageGrid.innerHTML = "";
  pages.forEach((page, index) => {
    const card = document.createElement("article");
    card.className = "pdf-page";
    card.draggable = true;
    card.dataset.id = page.id;
    if (page.id === selectedId) card.classList.add("is-selected");

    const canvas = document.createElement("canvas");
    canvas.width = 118;
    canvas.height = 150;

    const title = document.createElement("strong");
    title.textContent = (index + 1) + "쪽";
    const sourceName = document.createElement("span");
    sourceName.textContent = page.sourceName + " · " + (page.pageIndex + 1) + "쪽";

    card.append(title, canvas, sourceName);
    card.addEventListener("click", () => {
      selectedId = page.id;
      renderPages();
      setControls();
    });
    card.addEventListener("dragstart", event => {
      draggedId = page.id;
      card.classList.add("is-dragging");
      event.dataTransfer.effectAllowed = "move";
    });
    card.addEventListener("dragend", () => {
      draggedId = null;
      card.classList.remove("is-dragging");
    });
    card.addEventListener("dragover", event => {
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
    });
    card.addEventListener("drop", event => {
      event.preventDefault();
      if (!draggedId || draggedId === page.id) return;
      const from = pages.findIndex(item => item.id === draggedId);
      const to = pages.findIndex(item => item.id === page.id);
      if (from < 0 || to < 0) return;
      const [moved] = pages.splice(from, 1);
      pages.splice(to, 0, moved);
      selectedId = moved.id;
      renderPages();
      setControls();
    });

    pageGrid.appendChild(card);
    renderPageThumbnail(page, canvas);
  });
  setControls();
}

function moveSelected(offset) {
  const index = pages.findIndex(page => page.id === selectedId);
  const target = index + offset;
  if (index < 0 || target < 0 || target >= pages.length) return;
  const [moved] = pages.splice(index, 1);
  pages.splice(target, 0, moved);
  renderPages();
}

async function createPdf(selectedPages) {
  const output = await PDFLib.PDFDocument.create();
  for (const page of selectedPages) {
    const source = sources.find(item => item.id === page.sourceId);
    if (!source) continue;
    const [copied] = await output.copyPages(source.pdfDocument, [page.pageIndex]);
    output.addPage(copied);
  }
  return output;
}

function downloadBytes(bytes, name) {
  const blob = new Blob([bytes], { type: "application/pdf" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

async function downloadMerged() {
  if (!pages.length) return;
  setStatus("PDF를 생성하는 중...");
  downloadButton.disabled = true;
  try {
    const output = await createPdf(pages);
    const bytes = await output.save();
    downloadBytes(bytes, "merged-pages.pdf");
    setStatus("병합 및 페이지 순서 변경 PDF를 다운로드했습니다.");
  } catch (error) {
    setStatus("PDF 생성에 실패했습니다: " + error.message);
  } finally {
    setControls();
  }
}

function parseRanges(value, pageCount) {
  const ranges = [];
  if (!value.trim()) throw new Error("분할 범위를 입력하세요.");
  for (const part of value.split(",")) {
    const text = part.trim();
    if (!text) continue;
    if (/^\d+$/.test(text)) {
      const page = Number(text);
      if (page < 1 || page > pageCount) throw new Error("페이지 범위를 벗어난 번호가 있습니다.");
      ranges.push([page - 1, page - 1]);
    } else if (/^(\d+)\s*-\s*(\d+)$/.test(text)) {
      const match = text.match(/^(\d+)\s*-\s*(\d+)$/);
      let start = Number(match[1]);
      let end = Number(match[2]);
      if (start > end) [start, end] = [end, start];
      if (start < 1 || end > pageCount) throw new Error("페이지 범위를 벗어난 범위가 있습니다.");
      ranges.push([start - 1, end - 1]);
    } else {
      throw new Error("올바르지 않은 범위 형식입니다: " + text);
    }
  }
  return ranges;
}

async function splitRanges() {
  const ranges = parseRanges(document.getElementById("split-ranges").value, pages.length);
  setStatus("분할 PDF를 생성하는 중...");
  splitButton.disabled = true;
  try {
    for (let index = 0; index < ranges.length; index++) {
      const [start, end] = ranges[index];
      const selectedPages = pages.slice(start, end + 1);
      const output = await createPdf(selectedPages);
      const bytes = await output.save();
      downloadBytes(bytes, "pdf-pages-" + (start + 1) + "-" + (end + 1) + ".pdf");
      await new Promise(resolve => setTimeout(resolve, 350));
    }
    setStatus(ranges.length + "개의 분할 PDF를 생성했습니다.");
  } catch (error) {
    setStatus(error.message);
  } finally {
    setControls();
  }
}

async function splitEach() {
  if (pages.length > 100) {
    const confirmed = confirm("100쪽을 초과합니다. 100쪽 제한을 권장하는 이유는 브라우저 다운로드 차단을 방지하기 위해서입니다.");
    if (!confirmed) return;
  }
  setStatus("각 페이지를 개별 PDF로 생성하는 중...");
  splitEachButton.disabled = true;
  try {
    for (let index = 0; index < pages.length; index++) {
      const output = await createPdf([pages[index]]);
      const bytes = await output.save();
      downloadBytes(bytes, "pdf-page-" + (index + 1) + ".pdf");
      await new Promise(resolve => setTimeout(resolve, 350));
    }
    setStatus(pages.length + "개의 PDF를 생성했습니다.");
  } catch (error) {
    setStatus("분할에 실패했습니다: " + error.message);
  } finally {
    setControls();
  }
}

fileInput.addEventListener("change", event => addFiles(event.target.files));
["dragenter", "dragover"].forEach(name => dropZone.addEventListener(name, event => {
  event.preventDefault();
  dropZone.classList.add("is-dragging");
}));
["dragleave", "drop"].forEach(name => dropZone.addEventListener(name, event => {
  event.preventDefault();
  dropZone.classList.remove("is-dragging");
}));
dropZone.addEventListener("drop", event => addFiles(event.dataTransfer.files));

removeButton.addEventListener("click", () => {
  if (!selectedId) return;
  pages = pages.filter(page => page.id !== selectedId);
  selectedId = null;
  renderPages();
  setStatus(pages.length ? pages.length + "개 페이지가 남았습니다." : "PDF를 추가하세요.");
});
leftButton.addEventListener("click", () => moveSelected(-1));
rightButton.addEventListener("click", () => moveSelected(1));
document.getElementById("clear-pages").addEventListener("click", () => {
  sources = [];
  pages = [];
  selectedId = null;
  fileInput.value = "";
  renderPages();
  setStatus("PDF를 추가하세요.");
});
downloadButton.addEventListener("click", downloadMerged);
splitButton.addEventListener("click", splitRanges);
splitEachButton.addEventListener("click", splitEach);
